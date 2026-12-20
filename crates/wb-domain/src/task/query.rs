//! 今日、计划栏、日历与筛选。

use super::*;
use crate::date::local_hour_minute;
use std::collections::HashMap;

pub fn is_today_member(task: &Task, today: &str) -> bool {
    if task.is_done {
        return false;
    }
    match task_plan_day(task) {
        Some(day) => day.as_str() <= today,
        None => false,
    }
}

pub fn select_today_tasks<'a>(
    tasks: &'a [Task],
    today: &str,
    today_order: &[String],
) -> Vec<&'a Task> {
    let mut roots: Vec<&Task> = tasks
        .iter()
        .filter(|t| t.parent_id.is_none() && is_today_member(t, today))
        .collect();
    // Parent already today → children don't duplicate as roots (already filtered by parent_id)
    // 手动排序位置先建成索引：逐次 `position` 扫描会把排序退化成 O(n² log n)。
    let order_positions: HashMap<&str, usize> = today_order
        .iter()
        .enumerate()
        .map(|(idx, id)| (id.as_str(), idx))
        .collect();
    roots.sort_by_key(|task| {
        (
            order_positions
                .get(task.id.as_str())
                .copied()
                .unwrap_or(usize::MAX),
            task.created_at,
        )
    });
    roots
}

pub fn select_planner_tasks(tasks: &[Task]) -> Vec<&Task> {
    let mut out: Vec<&Task> = tasks
        .iter()
        .filter(|t| !t.is_done && task_plan_day(t).is_some())
        .collect();
    out.sort_by(|a, b| {
        let da = task_plan_day(a).unwrap_or_default();
        let db = task_plan_day(b).unwrap_or_default();
        da.cmp(&db)
            .then_with(|| a.due_with_time.cmp(&b.due_with_time))
            .then_with(|| a.created_at.cmp(&b.created_at))
    });
    out
}

/// Group already-sorted planner tasks into (day, tasks) buckets.
pub fn group_tasks_by_plan_day(tasks: &[Task]) -> Vec<(String, Vec<Task>)> {
    let mut groups: Vec<(String, Vec<Task>)> = Vec::new();
    for task in tasks {
        let day = task_plan_day(task).unwrap_or_else(|| "未排期".into());
        match groups.last_mut() {
            Some((d, list)) if *d == day => list.push(task.clone()),
            _ => groups.push((day, vec![task.clone()])),
        }
    }
    groups
}

/// Number of day columns in the planner calendar view.
pub const PLANNER_CALENDAR_COLUMNS: usize = 15;

/// Bucket root tasks into planner calendar columns.
/// Returns `(overdue, columns)` where `columns` aligns 1:1 with `day_columns`.
/// Tasks with plan day before the first column go into `overdue`;
/// tasks after the last column or without a plan day are omitted.
pub fn bucket_tasks_for_calendar(
    tasks: &[Task],
    day_columns: &[String],
) -> (Vec<Task>, Vec<Vec<Task>>) {
    let mut overdue = Vec::new();
    let mut columns: Vec<Vec<Task>> = day_columns.iter().map(|_| Vec::new()).collect();
    if day_columns.is_empty() {
        return (overdue, columns);
    }
    let first = day_columns.first().map(String::as_str).unwrap_or("");
    let last = day_columns.last().map(String::as_str).unwrap_or("");
    for task in tasks {
        if task.parent_id.is_some() || task.is_done {
            continue;
        }
        let Some(day) = task_plan_day(task) else {
            continue;
        };
        if day.as_str() < first {
            overdue.push(task.clone());
            continue;
        }
        if day.as_str() > last {
            continue;
        }
        if let Some(idx) = day_columns.iter().position(|d| d == &day) {
            columns[idx].push(task.clone());
        }
    }
    (overdue, columns)
}

/// Hourly schedule grid: first visible hour (inclusive) through last (exclusive).
pub const SCHEDULE_HOUR_START: u32 = 6;
pub const SCHEDULE_HOUR_END: u32 = 23;

/// Bucket root tasks for a single day's hourly schedule.
/// Returns `(all_day, by_hour)` where `by_hour[i]` is hour `SCHEDULE_HOUR_START + i`.
/// Timed tasks outside the visible window still appear under the clamped hour.
pub fn bucket_tasks_for_day_schedule(
    tasks: &[Task],
    day: &str,
) -> (Vec<Task>, Vec<(u32, Vec<Task>)>) {
    let hour_count = SCHEDULE_HOUR_END.saturating_sub(SCHEDULE_HOUR_START) as usize;
    let mut all_day = Vec::new();
    let mut by_hour: Vec<(u32, Vec<Task>)> = (0..hour_count)
        .map(|i| (SCHEDULE_HOUR_START + i as u32, Vec::new()))
        .collect();
    for task in tasks {
        if task.parent_id.is_some() || task.is_done {
            continue;
        }
        let Some(plan) = task_plan_day(task) else {
            continue;
        };
        if plan != day {
            continue;
        }
        match task.due_with_time {
            Some(ms) => {
                let (h, _) = local_hour_minute(ms);
                let clamped = h.clamp(SCHEDULE_HOUR_START, SCHEDULE_HOUR_END.saturating_sub(1));
                if let Some((_, list)) = by_hour.iter_mut().find(|(hour, _)| *hour == clamped) {
                    list.push(task.clone());
                }
            }
            None => all_day.push(task.clone()),
        }
    }
    (all_day, by_hour)
}

pub fn filter_tasks<'a>(
    tasks: &'a [Task],
    project_id: Option<&str>,
    done: Option<bool>,
    query: Option<&str>,
) -> Vec<&'a Task> {
    let q = query
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    tasks
        .iter()
        .filter(|t| {
            if let Some(pid) = project_id {
                if t.project_id != pid {
                    return false;
                }
            }
            if let Some(d) = done {
                if t.is_done != d {
                    return false;
                }
            }
            if let Some(ref q) = q {
                if !t.title.to_lowercase().contains(q) && !t.notes.to_lowercase().contains(q) {
                    return false;
                }
            }
            true
        })
        .collect()
}

pub fn sum_time_spent_on_day(map: &HashMap<String, i64>) -> i64 {
    map.values().sum()
}

pub fn settle_timer_segment(task: &mut Task, day: &str, elapsed_ms: i64, now: i64) {
    let entry = task.time_spent_on_day.entry(day.to_string()).or_insert(0);
    *entry += elapsed_ms.max(0);
    task.time_spent = sum_time_spent_on_day(&task.time_spent_on_day);
    task.updated_at = now;
}

/// 两次计时 checkpoint 的间隔超过它，就认为进程被挂起过（合盖睡眠 / 休眠 /
/// 被系统冻结），而不是用户真的在干活。正常间隔是 15 秒。
pub const TIMER_SLEEP_GAP_MS: i64 = 45_000;

/// 睡眠间隔里最多计入这么多：挂起前那一刻确实还在计时。
pub const TIMER_SLEEP_CREDIT_MS: i64 = 15_000;

/// 把两次 checkpoint 的间隔收敛成「可以计入工时」的那一部分。
///
/// 合盖 8 小时再打开，间隔是 8 小时，但那 8 小时不是工作；只补一个 tick，
/// 剩下的丢掉。UI 线程被一次长操作卡住十几秒属于正常范围，照实计入。
pub fn clamp_timer_elapsed(elapsed_ms: i64) -> i64 {
    let elapsed = elapsed_ms.max(0);
    if elapsed > TIMER_SLEEP_GAP_MS {
        TIMER_SLEEP_CREDIT_MS.min(elapsed)
    } else {
        elapsed
    }
}
