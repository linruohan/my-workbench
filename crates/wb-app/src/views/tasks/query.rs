//! 任务列表筛选、排序与提醒默认值。

use super::*;

/// 看板列归属：`active` 有计划日/时刻，`backlog` 还没排期，`done` 已完成。
pub(in crate::views::tasks) fn lane_has_task(lane: &str, task: &Task) -> bool {
    let planned = task.due_day.is_some() || task.due_with_time.is_some();
    match lane {
        "done" => task.is_done,
        "active" => !task.is_done && planned,
        _ => !task.is_done && !planned,
    }
}

/// 按手动顺序表排序，没出现在表里的按原顺序排在后面。
pub(in crate::views::tasks) fn sort_tasks_by_order(tasks: &mut [&Task], order: &[String]) {
    if order.is_empty() {
        return;
    }
    let positions: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(idx, id)| (id.as_str(), idx))
        .collect();
    tasks.sort_by_key(|task| {
        positions
            .get(task.id.as_str())
            .copied()
            .unwrap_or(usize::MAX)
    });
}

/// 把 `drag_id` 挪到 `target_id` 前 / 后；两个 id 都在列表里才算成功。
pub(in crate::views::tasks) fn move_id_in_order(
    ids: &mut Vec<String>,
    drag_id: &str,
    target_id: &str,
    after: bool,
) -> bool {
    let Some(from) = ids.iter().position(|id| id == drag_id) else {
        return false;
    };
    ids.remove(from);
    let Some(to) = ids.iter().position(|id| id == target_id) else {
        return false;
    };
    let at = if after { to + 1 } else { to };
    ids.insert(at, drag_id.to_string());
    true
}

pub(in crate::views::tasks) fn task_matches_query(task: &Task, query: &str) -> bool {
    task.title.to_lowercase().contains(query) || task.notes.to_lowercase().contains(query)
}

pub(in crate::views::tasks) fn filter_task_rows(
    tasks: &[(Task, usize)],
    query: &str,
) -> Vec<(Task, usize)> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return tasks.to_vec();
    }
    let mut out = Vec::new();
    let mut index = 0;
    while index < tasks.len() {
        if tasks[index].1 != 0 {
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < tasks.len() && tasks[end].1 > 0 {
            end += 1;
        }
        let root_hit = task_matches_query(&tasks[index].0, &query);
        if root_hit {
            out.extend(tasks[index..end].iter().cloned());
        } else {
            let children: Vec<_> = tasks[index + 1..end]
                .iter()
                .filter(|(task, _)| task_matches_query(task, &query))
                .cloned()
                .collect();
            if !children.is_empty() {
                out.push(tasks[index].clone());
                out.extend(children);
            }
        }
        index = end;
    }
    out
}

/// Keep an existing lead time when the clock moves. A task that already had a
/// time and no reminder stays quiet. A task with no clock yet uses the default.
pub(in crate::views::tasks) fn remind_for_moved_clock(
    task: &Task,
    due_ms: i64,
    fallback: Option<i64>,
) -> Option<i64> {
    match (task.due_with_time, task.remind_at) {
        (Some(old_due), Some(old_at)) if old_due >= old_at => {
            let option = milliseconds_diff_to_remind_option(old_due - old_at);
            shift_remind_at(due_ms, option)
        }
        (Some(_), None) => None,
        _ => fallback,
    }
}

pub(in crate::views::tasks) fn fill_capture_reminders(
    parsed: &mut wb_domain::QuickCaptureResult,
    default_at: impl Fn(i64) -> Option<i64>,
) {
    if parsed.remind_at.is_none()
        && let Some(due) = parsed.due_with_time
    {
        parsed.remind_at = default_at(due);
    }
    if parsed.deadline_remind_at.is_none()
        && parsed.remind_option == ReminderOptionId::None
        && let Some(due) = parsed.deadline_with_time
    {
        parsed.deadline_remind_at = default_at(due);
    }
}

pub(in crate::views::tasks) fn default_remind_at(state: &AppState, due_ms: i64) -> Option<i64> {
    let raw = state.with(|s| s.prefs.general.default_remind.clone());
    ReminderOptionId::parse(&raw).and_then(|option| shift_remind_at(due_ms, option))
}
