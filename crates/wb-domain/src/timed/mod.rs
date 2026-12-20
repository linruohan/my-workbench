use crate::date::{add_local_days, format_local_day, local_hour_minute, now_ms};
use crate::id::create_id;
use crate::types::{TimedRunOutcome, TimedSchedule, TimedTask};

pub const DEFAULT_AT_TIME: &str = "09:00";
pub const TIMED_TASK_MISS_GRACE_MS: i64 = 90_000;

pub fn normalize_at_time(raw: Option<&str>) -> String {
    match raw {
        Some(s) if s.len() == 5 && s.as_bytes()[2] == b':' => {
            let ok = s.chars().enumerate().all(
                |(i, c)| {
                    if i == 2 { c == ':' } else { c.is_ascii_digit() }
                },
            );
            if ok {
                return s.to_string();
            }
        }
        _ => {}
    }
    DEFAULT_AT_TIME.to_string()
}

pub fn normalize_timed_schedule(raw: TimedSchedule) -> TimedSchedule {
    match raw {
        TimedSchedule::Once { at } => TimedSchedule::Once {
            at: if at == 0 { now_ms() } else { at },
        },
        TimedSchedule::Preset { preset, at_time } => TimedSchedule::Preset {
            preset,
            at_time: normalize_at_time(Some(&at_time)),
        },
        TimedSchedule::Custom {
            every,
            unit,
            at_time,
            end_mode,
            end_date,
            end_time,
        } => TimedSchedule::Custom {
            every: every.max(1),
            unit,
            at_time: normalize_at_time(Some(&at_time)),
            end_mode,
            end_date,
            end_time: end_time.map(|t| normalize_at_time(Some(&t))),
        },
    }
}

pub fn create_timed_task_draft(
    title: Option<&str>,
    command: Option<&str>,
    schedule: Option<TimedSchedule>,
    now: Option<i64>,
) -> TimedTask {
    let now = now.unwrap_or_else(now_ms);
    let schedule = schedule.map(normalize_timed_schedule);
    let next = schedule.as_ref().and_then(|s| compute_next_run_at(s, now));
    TimedTask {
        id: create_id(now),
        title: title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "未命名定时任务".into()),
        command: command.unwrap_or("").to_string(),
        schedule,
        enabled: true,
        last_run_at: None,
        next_run_at: next,
        created_at: now,
        updated_at: now,
    }
}

pub fn patch_timed_task(
    task: &TimedTask,
    title: Option<&str>,
    command: Option<&str>,
    schedule: Option<Option<TimedSchedule>>,
    enabled: Option<bool>,
    last_run_at: Option<Option<i64>>,
    now: i64,
) -> TimedTask {
    let schedule = match schedule {
        Some(s) => s.map(normalize_timed_schedule),
        None => task.schedule.clone(),
    };
    let last = match last_run_at {
        Some(v) => v,
        None => task.last_run_at,
    };
    let from_ms = last.filter(|v| *v > 0).unwrap_or(now);
    let is_once = matches!(schedule, Some(TimedSchedule::Once { .. }));
    let has_run = last.filter(|v| *v > 0).is_some();
    let enabled = match enabled {
        Some(e) => e,
        None if is_once && has_run => false,
        None => task.enabled,
    };
    let next = match &schedule {
        None => None,
        Some(s) if is_once && has_run && !enabled => None,
        Some(s) => compute_next_run_at(s, from_ms),
    };

    TimedTask {
        id: task.id.clone(),
        title: title
            .map(|t| {
                let t = t.trim();
                if t.is_empty() {
                    "未命名定时任务".into()
                } else {
                    t.to_string()
                }
            })
            .unwrap_or_else(|| task.title.clone()),
        command: command
            .map(|c| c.to_string())
            .unwrap_or_else(|| task.command.clone()),
        schedule,
        enabled,
        last_run_at: last,
        next_run_at: next,
        created_at: task.created_at,
        updated_at: now,
    }
}

pub fn mark_timed_task_ran(task: &TimedTask, now: i64) -> TimedTask {
    patch_timed_task(task, None, None, None, None, Some(Some(now)), now)
}

/// Toggle enabled. Turning a stale task back on schedules the next future slot
/// from `now` and keeps the previous run timestamp.
pub fn set_timed_task_enabled(task: &TimedTask, enabled: bool, now: i64) -> TimedTask {
    let mut next = task.next_run_at;
    if enabled && next.map(|at| at <= now).unwrap_or(true) {
        next = task
            .schedule
            .as_ref()
            .and_then(|schedule| compute_next_run_at(schedule, now));
    }
    TimedTask {
        enabled,
        next_run_at: next,
        updated_at: now,
        ..task.clone()
    }
}

mod schedule;

pub use schedule::*;

pub fn is_timed_task_due(task: &TimedTask, now: i64) -> bool {
    task.enabled && task.next_run_at.map(|n| n <= now).unwrap_or(false)
}

pub fn is_timed_task_missed(task: &TimedTask, now: i64, grace_ms: i64) -> bool {
    task.enabled
        && task
            .next_run_at
            .map(|n| now - n > grace_ms)
            .unwrap_or(false)
}

pub fn is_timed_task_auto_due(task: &TimedTask, now: i64) -> bool {
    is_timed_task_due(task, now) && !is_timed_task_missed(task, now, TIMED_TASK_MISS_GRACE_MS)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimedRunState {
    Disabled,
    Unscheduled,
    Missed,
    Due,
    Soon,
    Scheduled,
}

pub fn timed_run_state(task: &TimedTask, now: i64) -> TimedRunState {
    if !task.enabled {
        return TimedRunState::Disabled;
    }
    let Some(next) = task.next_run_at else {
        return TimedRunState::Unscheduled;
    };
    if is_timed_task_missed(task, now, TIMED_TASK_MISS_GRACE_MS) {
        return TimedRunState::Missed;
    }
    if next <= now {
        return TimedRunState::Due;
    }
    if next - now <= 24 * 60 * 60 * 1000 {
        return TimedRunState::Soon;
    }
    TimedRunState::Scheduled
}

pub fn timed_run_outcome_label(status: TimedRunOutcome) -> &'static str {
    match status {
        TimedRunOutcome::Executed => "已执行",
        TimedRunOutcome::Skipped => "已跳过",
    }
}

pub fn timed_run_state_label(state: TimedRunState) -> &'static str {
    match state {
        TimedRunState::Disabled => "已停用",
        TimedRunState::Unscheduled => "未排期",
        TimedRunState::Missed => "已错过",
        TimedRunState::Due => "待执行",
        TimedRunState::Soon => "即将到期",
        TimedRunState::Scheduled => "已排期",
    }
}

pub fn format_timed_instant(ms: i64, now: i64) -> String {
    let day = format_local_day(ms);
    let today = format_local_day(now);
    let (hour, minute) = local_hour_minute(ms);
    let clock = format!("{hour:02}:{minute:02}");
    let day_label = if day == today {
        "今天".to_string()
    } else if add_local_days(&today, 1).as_deref() == Some(day.as_str()) {
        "明天".to_string()
    } else if add_local_days(&today, -1).as_deref() == Some(day.as_str()) {
        "昨天".to_string()
    } else {
        day.get(5..).unwrap_or(day.as_str()).to_string()
    };
    format!("{day_label} {clock}")
}

/// Missed and due tasks first, then upcoming, disabled last.
///
/// 只给出下标：定时页每帧都要按状态重排，克隆整份任务列表纯属浪费，
/// 借用下标就能直接读缓存里的任务。`timed_tasks_in_display_order` 保留给
/// 需要拥有结果的调用方。
pub fn timed_order_indices(tasks: &[TimedTask], now: i64) -> Vec<usize> {
    let mut out: Vec<usize> = (0..tasks.len()).collect();
    out.sort_by(|&a, &b| {
        let rank = |index: usize| match timed_run_state(&tasks[index], now) {
            TimedRunState::Missed => 0,
            TimedRunState::Due => 1,
            TimedRunState::Soon => 2,
            TimedRunState::Scheduled => 3,
            TimedRunState::Unscheduled => 4,
            TimedRunState::Disabled => 5,
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| {
                tasks[a]
                    .next_run_at
                    .unwrap_or(i64::MAX)
                    .cmp(&tasks[b].next_run_at.unwrap_or(i64::MAX))
            })
            .then_with(|| tasks[a].created_at.cmp(&tasks[b].created_at))
    });
    out
}

/// 排好序的副本；界面请改用 [`timed_order_indices`] 借用缓存。
pub fn timed_tasks_in_display_order(tasks: &[TimedTask], now: i64) -> Vec<TimedTask> {
    timed_order_indices(tasks, now)
        .into_iter()
        .map(|index| tasks[index].clone())
        .collect()
}

pub fn build_timed_task_prompt(task: &TimedTask) -> String {
    let sched = timed_schedule_label(task.schedule.as_ref());
    format!(
        "【定时任务】{}\n计划：{sched}\n指令：\n{}",
        task.title, task.command
    )
}

#[cfg(test)]
mod tests;
