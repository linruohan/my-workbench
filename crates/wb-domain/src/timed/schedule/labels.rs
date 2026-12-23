//! 定时计划文案。

use super::super::normalize_timed_schedule;
use crate::types::{EndMode, TimedIntervalUnit, TimedSchedule, TimedSchedulePreset};
use chrono::{Local, TimeZone};

pub fn timed_preset_label(preset: TimedSchedulePreset) -> &'static str {
    match preset {
        TimedSchedulePreset::Hourly => "每小时",
        TimedSchedulePreset::Daily => "每天",
        TimedSchedulePreset::Weekdays => "每工作日",
        TimedSchedulePreset::Weekly => "每周",
        TimedSchedulePreset::Monthly => "每月",
    }
}

pub fn timed_interval_unit_label(unit: TimedIntervalUnit) -> &'static str {
    match unit {
        TimedIntervalUnit::Minute => "分钟",
        TimedIntervalUnit::Hour => "小时",
        TimedIntervalUnit::Day => "天",
        TimedIntervalUnit::Week => "周",
        TimedIntervalUnit::Month => "个月",
        TimedIntervalUnit::Year => "年",
    }
}

pub fn timed_schedule_label(schedule: Option<&TimedSchedule>) -> String {
    let Some(schedule) = schedule else {
        return "未设置计划".into();
    };
    let s = normalize_timed_schedule(schedule.clone());
    match s {
        TimedSchedule::Once { at } => {
            let dt = Local
                .timestamp_millis_opt(at)
                .single()
                .or_else(|| Local.timestamp_millis_opt(0).single())
                .expect("unix epoch is a valid local timestamp");
            format!("一次性 · {}", dt.format("%Y/%m/%d %H:%M"))
        }
        TimedSchedule::Preset { preset, at_time } => {
            if matches!(preset, TimedSchedulePreset::Hourly) {
                timed_preset_label(preset).into()
            } else {
                format!("{} · {at_time}", timed_preset_label(preset))
            }
        }
        TimedSchedule::Custom {
            every,
            unit,
            at_time,
            end_mode,
            end_date,
            end_time,
        } => {
            let unit_l = timed_interval_unit_label(unit);
            let base = format!("每 {every} {unit_l}");
            let with_time = if matches!(unit, TimedIntervalUnit::Minute | TimedIntervalUnit::Hour) {
                base
            } else {
                format!("{base}，{at_time}")
            };
            if matches!(end_mode, EndMode::OnDate) {
                if let Some(d) = end_date {
                    return match end_time {
                        Some(t) => format!("{with_time} · 至 {d} {t}"),
                        None => format!("{with_time} · 至 {d}"),
                    };
                }
            }
            with_time
        }
    }
}
