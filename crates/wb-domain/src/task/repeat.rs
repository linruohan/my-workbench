//! 任务重复计划的解析、推进与文案。

use super::*;
use crate::DomainError;
use crate::date::{local_hour_minute, now_ms};
use crate::timed::{compute_next_run_at, make_preset_schedule, timed_schedule_label};
use crate::types::{TaskCompletion, TimedSchedule, TimedSchedulePreset};

pub fn parse_repeat_schedule(raw: &str) -> Option<TimedSchedule> {
    serde_json::from_str(raw).ok()
}

pub fn encode_repeat_schedule(schedule: &TimedSchedule) -> String {
    serde_json::to_string(schedule).unwrap_or_default()
}

pub fn set_task_repeat_preset(
    task: &mut Task,
    preset: Option<TimedSchedulePreset>,
) -> Result<(), DomainError> {
    if preset.is_some() && task.parent_id.is_some() {
        return Err(DomainError::new("子任务不能设置重复"));
    }
    let at_time = task
        .due_with_time
        .map(|ms| {
            let (hour, minute) = local_hour_minute(ms);
            format!("{hour:02}:{minute:02}")
        })
        .unwrap_or_else(|| "09:00".to_string());
    task.repeat_cfg_id =
        preset.map(|preset| encode_repeat_schedule(&make_preset_schedule(preset, &at_time)));
    task.updated_at = now_ms();
    Ok(())
}

pub fn task_repeat_preset(task: &Task) -> Option<TimedSchedulePreset> {
    match task
        .repeat_cfg_id
        .as_deref()
        .and_then(parse_repeat_schedule)?
    {
        TimedSchedule::Preset { preset, .. } => Some(preset),
        _ => None,
    }
}

pub fn task_repeat_label(task: &Task) -> String {
    task.repeat_cfg_id
        .as_deref()
        .and_then(parse_repeat_schedule)
        .map(|s| timed_schedule_label(Some(&s)))
        .unwrap_or_else(|| "不重复".into())
}

/// Completing a repeating task advances its plan instead of staying done.
/// Returns `true` when the task was reopened with the next occurrence.
pub fn try_advance_repeat(task: &mut Task, now: i64) -> bool {
    if task.parent_id.is_some() {
        return false;
    }
    let Some(raw) = task.repeat_cfg_id.as_deref() else {
        return false;
    };
    let Some(schedule) = parse_repeat_schedule(raw) else {
        return false;
    };
    if matches!(schedule, TimedSchedule::Once { .. }) {
        return false;
    }

    let from = task
        .due_with_time
        .or_else(|| {
            task.due_day
                .as_ref()
                .and_then(|d| crate::date::at_local_time(d, 9, 0))
        })
        .unwrap_or(now);

    // 晚完成时不能从「原来的计划日」往后推：推到的是仍在过去的下一次，
    // 任务一勾完就变成逾期。锚点取计划日与现在中较晚的那个，早完成仍然
    // 按原计划日往后推，语义不变。
    let anchor = from.max(now);
    let next = compute_next_run_at(&schedule, anchor)
        .filter(|n| *n > now)
        .or_else(|| compute_next_run_at(&schedule, now))
        .filter(|n| *n > now);
    let Some(next) = next else {
        return false;
    };

    let previous_due = task.due_with_time;
    let previous_remind = task.remind_at;
    // 滚到下一次之前，把这次完成记进历史：任务本身被复用，不记就永远看不到
    // 「已完成」页里的重复任务痕迹。
    const MAX_COMPLETION_LOG: usize = 50;
    task.completion_log.push(TaskCompletion {
        done_at: now,
        day: format_local_day(now),
        time_spent: task.time_spent,
    });
    let overflow = task.completion_log.len().saturating_sub(MAX_COMPLETION_LOG);
    if overflow > 0 {
        task.completion_log.drain(0..overflow);
    }
    mark_task_incomplete(task, now);
    // 重复任务的每一次都带明确的墙钟。00:00 是用户显式选的时刻
    // （`set_task_repeat_preset` 只在任务本来没有时刻时才回落到 09:00），
    // 不能像以前那样悄悄降级成「全天」——那样提醒与排序都会变。
    task.due_with_time = Some(next);
    task.due_day = None;
    task.remind_at = match (previous_due, previous_remind, task.due_with_time) {
        (Some(old_due), Some(old_at), Some(new_due)) if old_due >= old_at => {
            let option = crate::reminder::milliseconds_diff_to_remind_option(old_due - old_at);
            crate::reminder::shift_remind_at(new_due, option)
        }
        _ => None,
    };
    task.updated_at = now;
    true
}
