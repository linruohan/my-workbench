use crate::date::{format_local_day, now_ms};
use crate::id::create_id;
use crate::types::{INBOX_PROJECT_ID, Project, SchedulePatch, Task};
use std::collections::HashMap;

pub fn create_inbox_project(now: i64) -> Project {
    Project {
        id: INBOX_PROJECT_ID.into(),
        title: "收件箱".into(),
        is_archived: false,
        is_done: false,
        done_on: None,
        created_at: now,
        updated_at: now,
    }
}

pub fn create_task_draft(
    title: &str,
    project_id: Option<&str>,
    parent_id: Option<&str>,
    now: Option<i64>,
) -> Task {
    let now = now.unwrap_or_else(now_ms);
    Task {
        id: create_id(now),
        project_id: project_id.unwrap_or(INBOX_PROJECT_ID).to_string(),
        parent_id: parent_id.map(|s| s.to_string()),
        title: title.trim().to_string(),
        notes: String::new(),
        is_done: false,
        done_on: None,
        due_day: None,
        due_with_time: None,
        deadline_day: None,
        deadline_with_time: None,
        remind_at: None,
        deadline_remind_at: None,
        time_estimate: 0,
        time_spent: 0,
        time_spent_on_day: HashMap::new(),
        repeat_cfg_id: None,
        completion_log: Vec::new(),
        created_at: now,
        updated_at: now,
    }
}

pub fn apply_schedule_patch(task: &mut Task, patch: &SchedulePatch) {
    if let Some(ref due_day) = patch.due_day {
        task.due_day = due_day.clone();
        if due_day.is_some() {
            task.due_with_time = None;
        }
    }
    if let Some(ref due_with_time) = patch.due_with_time {
        task.due_with_time = *due_with_time;
        if due_with_time.is_some() {
            task.due_day = None;
        }
    }
    if let Some(ref deadline_day) = patch.deadline_day {
        task.deadline_day = deadline_day.clone();
        if deadline_day.is_some() {
            task.deadline_with_time = None;
        }
    }
    if let Some(ref deadline_with_time) = patch.deadline_with_time {
        task.deadline_with_time = *deadline_with_time;
        if deadline_with_time.is_some() {
            task.deadline_day = None;
        }
    }
    if let Some(remind_at) = patch.remind_at {
        task.remind_at = remind_at;
    }
    if let Some(deadline_remind_at) = patch.deadline_remind_at {
        task.deadline_remind_at = deadline_remind_at;
    }
}

/// 计划时刻优先：同时有日和时刻时清掉日字段，与读取口径一致。
pub fn normalize_task_schedule(task: &mut Task) {
    if task.due_with_time.is_some() {
        task.due_day = None;
    }
    if task.deadline_with_time.is_some() {
        task.deadline_day = None;
    }
}

pub fn clear_plan_fields(task: &mut Task) {
    task.due_day = None;
    task.due_with_time = None;
    task.remind_at = None;
}

pub fn mark_task_complete(task: &mut Task, now: i64) {
    task.is_done = true;
    task.done_on = Some(now);
    task.remind_at = None;
    task.deadline_remind_at = None;
    task.updated_at = now;
}

pub fn mark_task_incomplete(task: &mut Task, now: i64) {
    task.is_done = false;
    task.done_on = None;
    task.updated_at = now;
}

pub fn task_plan_day(task: &Task) -> Option<String> {
    if let Some(ms) = task.due_with_time {
        return Some(format_local_day(ms));
    }
    task.due_day.clone()
}

pub fn task_is_overdue(task: &Task, today: &str) -> bool {
    !task.is_done && task_plan_day(task).is_some_and(|day| day.as_str() < today)
}

/// `(done, total)` for direct children only.
pub fn task_child_counts(tasks: &[Task], parent_id: &str) -> (usize, usize) {
    let mut done = 0usize;
    let mut total = 0usize;
    for task in tasks {
        if task.parent_id.as_deref() == Some(parent_id) {
            total += 1;
            if task.is_done {
                done += 1;
            }
        }
    }
    (done, total)
}

/// 一次扫完全部任务，按父任务归组直接子任务，子任务按 `created_at` 排序。
/// 列表渲染里逐行调用 [`task_child_counts`] 是 O(行数 × 任务数)，这里只做一次 O(n)。
pub fn child_index(tasks: &[Task]) -> HashMap<&str, Vec<&Task>> {
    let mut index: HashMap<&str, Vec<&Task>> = HashMap::new();
    for task in tasks {
        if let Some(parent) = task.parent_id.as_deref() {
            index.entry(parent).or_default().push(task);
        }
    }
    for kids in index.values_mut() {
        kids.sort_by_key(|task| task.created_at);
    }
    index
}

/// 每个父任务的直接子任务 `(已完成数, 总数)`，一次 O(n) 算好供整页复用。
pub fn child_counts_by_parent(tasks: &[Task]) -> HashMap<&str, (usize, usize)> {
    let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
    for task in tasks {
        let Some(parent) = task.parent_id.as_deref() else {
            continue;
        };
        let entry = counts.entry(parent).or_insert((0, 0));
        entry.1 += 1;
        if task.is_done {
            entry.0 += 1;
        }
    }
    counts
}

pub fn task_has_children(tasks: &[Task], parent_id: &str) -> bool {
    tasks
        .iter()
        .any(|task| task.parent_id.as_deref() == Some(parent_id))
}

mod labels;
mod query;
mod repeat;

pub use labels::*;
pub use query::*;
pub use repeat::*;

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
