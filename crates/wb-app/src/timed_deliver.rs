//! Deliver due timed tasks into an Agent thread (async model turn).

use crate::state::AppState;
use gpui_kit::*;
use wb_agent::{ModelReply, begin_user_turn, create_thread, finish_user_turn, resolve_turn_reply};
use wb_domain::{
    NotificationKind, TimedRunOutcome, TimedRunRecord, TimedTask, build_timed_task_prompt,
    create_id, format_timed_instant, mark_timed_task_ran, now_ms,
};

/// Mark ran + notify, then enqueue an async Agent turn with the timed prompt.
pub fn fire_timed_task<T: 'static>(
    state: &AppState,
    task: &TimedTask,
    cx: &mut Context<T>,
    on_done: impl FnOnce(&mut T, &mut Context<T>) + 'static,
) {
    let prompt = build_timed_task_prompt(task);
    let command_preview = if task.command.trim().is_empty() {
        "（无指令，仅通知）".to_string()
    } else {
        task.command.clone()
    };

    let now = now_ms();
    let updated = mark_timed_task_ran(task, now);
    state.with_mut(|s| {
        s.repo.upsert_timed_task(updated);
        s.repo.append_timed_run(TimedRunRecord {
            id: create_id(now),
            task_id: task.id.clone(),
            ran_at: now,
            status: TimedRunOutcome::Executed,
        });
    });
    state.push_notification(
        NotificationKind::System,
        &format!("定时任务：{}", task.title),
        &command_preview,
        Some(&task.id),
    );
    state.persist_if_dirty();

    if task.command.trim().is_empty() {
        return;
    }

    let proxy = state.with(|s| s.prefs.http_proxy.clone());
    // 没有工作区就没有会话可建：宁可留一条能看懂的通知，也不要在这条路径上
    // panic（持锁 panic 会毒化 AppState，之后整个界面点不动）。
    let Some(workspace_id) = state.with(|s| {
        s.repo
            .list_agent_workspaces()
            .into_iter()
            .next()
            .map(|ws| ws.id)
    }) else {
        state.push_notification(
            NotificationKind::System,
            &format!("定时任务：{}", task.title),
            "还没有工作区，这次定时投递没有交给 Agent；先新建一个工作区即可。",
            Some(&task.id),
        );
        state.persist_if_dirty();
        return;
    };
    let thread = state.with_mut(|s| {
        let title = format!("定时：{}", task.title);
        // Reuse an open thread with the same title if present; else create.
        if let Some(existing) = s
            .repo
            .list_agent_threads()
            .into_iter()
            .find(|t| t.title == title && t.archived_at.is_none())
        {
            s.active_thread_id = Some(existing.id.clone());
            existing
        } else {
            let thread = create_thread(
                &workspace_id,
                &title,
                s.prefs.agent.default_model_ref.as_deref(),
            );
            let id = thread.id.clone();
            s.repo.upsert_agent_thread(thread.clone());
            s.active_thread_id = Some(id);
            thread
        }
    });

    let pending = state.with_mut(|s| begin_user_turn(&mut s.repo, &thread, &prompt));
    state.persist_if_dirty();
    state.remember_session();

    let state2 = state.clone();
    cx.spawn(async move |this, cx| {
        let pending2 = pending.clone();
        let proxy2 = proxy.clone();
        let reply = cx
            .background_executor()
            .spawn(async move {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                // 建不出 runtime 时回一段能看懂的错误，不要拖垮整个进程。
                let Ok(rt) = rt else {
                    return ModelReply {
                        content: "定时任务执行失败：无法初始化异步运行时".into(),
                        ..ModelReply::default()
                    };
                };
                rt.block_on(resolve_turn_reply(&pending2, proxy2.as_deref()))
            })
            .await;

        this.update(cx, move |this, cx| {
            state2.with_mut(|s| {
                finish_user_turn(&mut s.repo, &pending, reply);
            });
            state2.persist_if_dirty();
            on_done(this, cx);
        })
        .ok();
    })
    .detach();
}

/// Advance schedule without delivering to Agent.
///
/// 手动「跳过」与启动/定时 tick 的「错过太久自动推进」共用：两者都只推进到
/// 下一次未来时点、留一条 `Skipped` 记录，并说明下次什么时候跑。
pub fn skip_timed_task(state: &AppState, task: &TimedTask) {
    let now = now_ms();
    let updated = mark_timed_task_ran(task, now);
    let body = match updated.next_run_at {
        Some(at) => format!("已跳过本次；下次执行：{}", format_timed_instant(at, now)),
        None => "已跳过本次；任务已停用（一次性任务不会再次执行）".to_string(),
    };
    state.with_mut(|s| {
        s.repo.upsert_timed_task(updated);
        s.repo.append_timed_run(TimedRunRecord {
            id: create_id(now),
            task_id: task.id.clone(),
            ran_at: now,
            status: TimedRunOutcome::Skipped,
        });
    });
    state.push_notification(
        NotificationKind::System,
        &format!("已跳过：{}", task.title),
        &body,
        Some(&task.id),
    );
    state.persist_if_dirty();
}
