//! 工具侧任务计时。跑表状态写在 `prefs.json` 的会话字段里，和界面共用。

use super::*;

pub(in crate::execute) struct RunningTimer {
    task_id: String,
    started: i64,
}

fn read_running_timer() -> Result<Option<RunningTimer>, String> {
    let prefs = load_prefs().map_err(|err| format!("读取计时状态失败: {err}"))?;
    Ok(
        match (prefs.session.timer_task_id, prefs.session.timer_started_at) {
            (Some(task_id), Some(started)) => Some(RunningTimer { task_id, started }),
            _ => None,
        },
    )
}

fn write_running_timer(timer: Option<&RunningTimer>) -> Result<(), String> {
    update_prefs(|prefs| {
        prefs.session.timer_revision = prefs.session.timer_revision.saturating_add(1);
        match timer {
            Some(running) => {
                prefs.session.timer_task_id = Some(running.task_id.clone());
                prefs.session.timer_started_at = Some(running.started);
            }
            None => {
                prefs.session.timer_task_id = None;
                prefs.session.timer_started_at = None;
            }
        }
        Ok(())
    })
    .map_err(|err| format!("写入计时状态失败: {err}"))
}

pub(in crate::execute) fn settle_running(
    repo: &mut MemoryWorkbenchRepository,
    running: RunningTimer,
) -> String {
    let now = now_ms();
    let elapsed = (now - running.started).max(0);
    if let Some(mut task) = repo.get_task(&running.task_id).cloned() {
        let day = format_local_day(now);
        settle_timer_segment(&mut task, &day, elapsed, now);
        let title = task.title.clone();
        repo.upsert_task(task);
        format!("已停止「{title}」计时，记入 {elapsed}ms")
    } else {
        "计时任务已不存在，已停止".into()
    }
}

pub(in crate::execute) fn start_tool_timer(
    repo: &mut MemoryWorkbenchRepository,
    args: &Value,
) -> Result<String, String> {
    let task = resolve_task(repo, args)?;
    if task.parent_id.is_none()
        && repo
            .list_tasks()
            .iter()
            .any(|t| t.parent_id.as_deref() == Some(task.id.as_str()))
    {
        return Err("有子任务的父任务不能直接计时".into());
    }
    let previous = read_running_timer()?;
    let settled = if let Some(prev) = previous {
        settle_running(repo, prev)
    } else {
        String::new()
    };
    write_running_timer(Some(&RunningTimer {
        task_id: task.id.clone(),
        started: now_ms(),
    }))?;
    let msg = format!("开始为「{}」计时", task.title);
    if settled.is_empty() {
        Ok(msg)
    } else {
        Ok(format!("{settled}\n{msg}"))
    }
}

pub(in crate::execute) fn stop_tool_timer(
    repo: &mut MemoryWorkbenchRepository,
) -> Result<String, String> {
    match read_running_timer()? {
        Some(running) => {
            let message = settle_running(repo, running);
            write_running_timer(None)?;
            Ok(message)
        }
        None => Err("没有正在进行的计时".into()),
    }
}

pub(in crate::execute) fn running_timer_task_id() -> Option<String> {
    read_running_timer()
        .ok()
        .flatten()
        .map(|running| running.task_id)
}
