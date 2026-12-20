//! 工具侧任务计时。

use super::*;

pub(in crate::execute) struct RunningTimer {
    task_id: String,
    started: i64,
}

pub(in crate::execute) fn tool_timer() -> &'static Mutex<Option<RunningTimer>> {
    static TIMER: OnceLock<Mutex<Option<RunningTimer>>> = OnceLock::new();
    TIMER.get_or_init(|| Mutex::new(None))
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
    let previous = tool_timer().lock().unwrap().take();
    let settled = if let Some(prev) = previous {
        settle_running(repo, prev)
    } else {
        String::new()
    };
    *tool_timer().lock().unwrap() = Some(RunningTimer {
        task_id: task.id.clone(),
        started: now_ms(),
    });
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
    let previous = tool_timer().lock().unwrap().take();
    match previous {
        Some(running) => Ok(settle_running(repo, running)),
        None => Err("没有正在进行的计时".into()),
    }
}
