//! 定时计划构造。

use super::super::normalize_at_time;
use super::next::clock_hour_minute;
use crate::date::{add_local_days, at_local_time, format_local_day};
use crate::types::{EndMode, TimedIntervalUnit, TimedSchedule, TimedSchedulePreset};

/// Next clock occurrence: later today, otherwise the same clock tomorrow.
pub fn once_at_from_clock(now: i64, at_time: &str) -> i64 {
    let today = format_local_day(now);
    let (hour, minute) = clock_hour_minute(at_time);
    let today_at = at_local_time(&today, hour, minute).unwrap_or(now);
    if today_at > now {
        return today_at;
    }
    add_local_days(&today, 1)
        .and_then(|day| at_local_time(&day, hour, minute))
        .unwrap_or(today_at)
}

/// One shot at a chosen local date and clock. An unreadable date falls back to the next clock.
pub fn make_once_on_day(day: &str, at_time: &str, now: i64) -> TimedSchedule {
    let (hour, minute) = clock_hour_minute(at_time);
    let at = crate::date::at_local_time(day.trim(), hour, minute)
        .unwrap_or_else(|| once_at_from_clock(now, at_time));
    TimedSchedule::Once { at }
}

pub fn make_preset_schedule(preset: TimedSchedulePreset, at_time: &str) -> TimedSchedule {
    TimedSchedule::Preset {
        preset,
        at_time: normalize_at_time(Some(at_time)),
    }
}

pub fn make_custom_schedule(every: i64, unit: TimedIntervalUnit, at_time: &str) -> TimedSchedule {
    make_custom_schedule_ending(every, unit, at_time, None, None)
}

pub fn make_custom_schedule_ending(
    every: i64,
    unit: TimedIntervalUnit,
    at_time: &str,
    end_date: Option<&str>,
    end_time: Option<&str>,
) -> TimedSchedule {
    let end_date = end_date
        .map(str::trim)
        .filter(|day| !day.is_empty())
        .filter(|day| crate::date::parse_local_day(day).is_some())
        .map(str::to_string);
    let end_time = end_date.as_ref().and_then(|_| {
        end_time
            .map(str::trim)
            .filter(|clock| !clock.is_empty())
            .map(|clock| normalize_at_time(Some(clock)))
    });
    TimedSchedule::Custom {
        every: every.max(1),
        unit,
        at_time: normalize_at_time(Some(at_time)),
        end_mode: if end_date.is_some() {
            EndMode::OnDate
        } else {
            EndMode::Never
        },
        end_date,
        end_time,
    }
}
