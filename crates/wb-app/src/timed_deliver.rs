//! 把到期的定时任务投递进当前 Hadron 会话。

use crate::state::AppState;
use gpui_kit::*;
use wb_domain::{
    NotificationKind, TimedRunOutcome, TimedRunRecord, TimedTask, build_timed_task_prompt,
    create_id, format_timed_instant, mark_timed_task_ran,
};
use wb_store::now_ms;

/// 标记已跑并通知，再把提示词写进当前 Hadron 会话。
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
    crate::state::persist_in_background(state.clone(), cx);

    if task.command.trim().is_empty() {
        return;
    }

    let target = state.with(|s| {
        let root = s.hadron_workspace_root.clone()?;
        let workspace = s.hadron_workspace_index?;
        let session = s
            .hadron_session_id
            .clone()
            .unwrap_or_else(|| "active".to_string());
        Some((root, workspace, session))
    });
    let Some((root, workspace, session_id)) = target else {
        state.push_notification(
            NotificationKind::System,
            &format!("定时任务：{}", task.title),
            "还没有可用的工作区，这次定时投递没有交给会话；先打开一个工作区即可。",
            Some(&task.id),
        );
        crate::state::persist_in_background(state.clone(), cx);
        return;
    };

    let field = wb_hadron::app::session_field_path(std::path::Path::new(&root), &session_id);
    state.with_mut(|s| {
        s.pending_hadron_focus = Some((workspace, session_id.clone()));
    });

    let state2 = state.clone();
    let title = task.title.clone();
    let task_id = task.id.clone();
    cx.spawn(async move |this, cx| {
        let field_for_delivery = field.clone();
        let prompt_for_delivery = prompt.clone();
        let outcome = cx
            .background_executor()
            .spawn(async move {
                wb_hadron::app::deliver_human_message(&field_for_delivery, &prompt_for_delivery)
            })
            .await;

        this.update(cx, move |this, cx| {
            if let Err(err) = outcome {
                state2.with_mut(|s| s.pending_hadron_focus = None);
                state2.push_notification(
                    NotificationKind::System,
                    &format!("定时任务：{title}"),
                    &format!("投递到 Hadron 会话失败：{err:#}"),
                    Some(&task_id),
                );
                crate::state::persist_in_background(state2.clone(), cx);
            }
            on_done(this, cx);
        })
        .ok();
    })
    .detach();
}

/// 只推进计划，不投递给 Agent。
///
/// 手动「跳过」与启动/定时 tick 的「错过太久自动推进」共用：两者都只推进到
/// 下一次未来时点、留一条 `Skipped` 记录，并说明下次什么时候跑。
pub fn skip_timed_task<T: 'static>(state: &AppState, task: &TimedTask, cx: &mut Context<T>) {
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
    crate::state::persist_in_background(state.clone(), cx);
}
