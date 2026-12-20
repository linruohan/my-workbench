//! 任务计划、截止、提醒与耗时文案。

use super::*;
use crate::date::{add_local_days, format_local_day, local_hour_minute};

pub fn format_moment_label(ms: i64, today: &str) -> String {
    let day = format_local_day(ms);
    let (hour, minute) = local_hour_minute(ms);
    format!("{} {hour:02}:{minute:02}", relative_day_label(&day, today))
}

pub fn relative_day_label(day: &str, today: &str) -> String {
    if day == today {
        return "今天".into();
    }
    if add_local_days(today, 1).as_deref() == Some(day) {
        return "明天".into();
    }
    if add_local_days(today, -1).as_deref() == Some(day) {
        return "昨天".into();
    }
    if day < today {
        return format!("逾期 {}", short_month_day(day));
    }
    short_month_day(day)
}

fn short_month_day(day: &str) -> String {
    day.get(5..).unwrap_or(day).to_string()
}

pub fn format_plan_chip(task: &Task, today: &str) -> Option<String> {
    let day = task_plan_day(task)?;
    if let Some(ms) = task.due_with_time {
        return Some(format_moment_label(ms, today));
    }
    Some(relative_day_label(&day, today))
}

pub fn format_deadline_chip(task: &Task, today: &str) -> Option<String> {
    if let Some(ms) = task.deadline_with_time {
        return Some(format!("截止 {}", format_moment_label(ms, today)));
    }
    let day = task.deadline_day.as_deref()?;
    Some(format!("截止 {}", relative_day_label(day, today)))
}

pub fn format_remind_chip(task: &Task, today: &str) -> Option<String> {
    let plan = task
        .remind_at
        .map(|ms| format!("提醒 {}", format_moment_label(ms, today)));
    let deadline = task
        .deadline_remind_at
        .map(|ms| format!("截止提醒 {}", format_moment_label(ms, today)));
    match (plan, deadline) {
        (Some(plan), Some(deadline)) => Some(format!("{plan} · {deadline}")),
        (Some(plan), None) => Some(plan),
        (None, Some(deadline)) => Some(deadline),
        (None, None) => None,
    }
}

pub fn format_spent_label(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let mins = ms / 60_000;
    if mins < 1 {
        return "不足 1 分钟".into();
    }
    if mins < 60 {
        return format!("{mins} 分钟");
    }
    let hours = mins / 60;
    let remain = mins % 60;
    if remain == 0 {
        format!("{hours} 小时")
    } else {
        format!("{hours} 小时 {remain} 分")
    }
}
