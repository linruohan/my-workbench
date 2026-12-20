//! 定时计划下次运行时刻。

use super::super::{normalize_at_time, normalize_timed_schedule};
use crate::types::{EndMode, TimedIntervalUnit, TimedSchedule, TimedSchedulePreset};
use chrono::{Datelike, Local, TimeZone, Timelike, Weekday};

fn apply_at_time(date: &mut chrono::DateTime<Local>, at_time: &str) {
    let parts: Vec<_> = normalize_at_time(Some(at_time))
        .split(':')
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    let hh = parts.first().copied().unwrap_or(9);
    let mm = parts.get(1).copied().unwrap_or(0);
    *date = date
        .with_hour(hh)
        .and_then(|d| d.with_minute(mm))
        .and_then(|d| d.with_second(0))
        .and_then(|d| d.with_nanosecond(0))
        .unwrap_or(*date);
}

fn add_months_clamped(date: &mut chrono::DateTime<Local>, months: i32) {
    let day = date.day();
    let mut d = date.with_day(1).unwrap_or(*date);
    let (y, m) = {
        let total = d.year() * 12 + (d.month() as i32 - 1) + months;
        let y = total.div_euclid(12);
        let m = (total.rem_euclid(12) + 1) as u32;
        (y, m)
    };
    d = d.with_year(y).and_then(|x| x.with_month(m)).unwrap_or(d);
    let last = chrono::NaiveDate::from_ymd_opt(d.year(), d.month(), 1)
        .and_then(|n| n.with_day(1))
        .map(|n| {
            let next = if n.month() == 12 {
                chrono::NaiveDate::from_ymd_opt(n.year() + 1, 1, 1)
            } else {
                chrono::NaiveDate::from_ymd_opt(n.year(), n.month() + 1, 1)
            };
            next.and_then(|x| x.pred_opt())
                .map(|x| x.day())
                .unwrap_or(28)
        })
        .unwrap_or(28);
    *date = d.with_day(day.min(last)).unwrap_or(d);
}

pub fn compute_next_run_at(schedule: &TimedSchedule, from_ms: i64) -> Option<i64> {
    let s = normalize_timed_schedule(schedule.clone());
    let from = Local.timestamp_millis_opt(from_ms).single()?;

    match s {
        TimedSchedule::Once { at } => Some(at),
        TimedSchedule::Preset { preset, at_time } => match preset {
            TimedSchedulePreset::Hourly => {
                let mut d = from + chrono::Duration::hours(1);
                d = d
                    .with_minute(0)
                    .and_then(|x| x.with_second(0))
                    .and_then(|x| x.with_nanosecond(0))
                    .unwrap_or(d);
                Some(d.timestamp_millis())
            }
            TimedSchedulePreset::Daily => {
                let mut d = from;
                apply_at_time(&mut d, &at_time);
                if d.timestamp_millis() <= from_ms {
                    d += chrono::Duration::days(1);
                    apply_at_time(&mut d, &at_time);
                }
                Some(d.timestamp_millis())
            }
            TimedSchedulePreset::Weekdays => {
                let mut d = from;
                apply_at_time(&mut d, &at_time);
                if d.timestamp_millis() <= from_ms {
                    d += chrono::Duration::days(1);
                    apply_at_time(&mut d, &at_time);
                }
                while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                    d += chrono::Duration::days(1);
                    apply_at_time(&mut d, &at_time);
                }
                Some(d.timestamp_millis())
            }
            TimedSchedulePreset::Weekly => {
                let mut d = from;
                apply_at_time(&mut d, &at_time);
                if d.timestamp_millis() <= from_ms {
                    d += chrono::Duration::weeks(1);
                    apply_at_time(&mut d, &at_time);
                }
                Some(d.timestamp_millis())
            }
            TimedSchedulePreset::Monthly => {
                let mut d = from;
                apply_at_time(&mut d, &at_time);
                if d.timestamp_millis() <= from_ms {
                    add_months_clamped(&mut d, 1);
                    apply_at_time(&mut d, &at_time);
                }
                Some(d.timestamp_millis())
            }
        },
        TimedSchedule::Custom {
            every,
            unit,
            at_time,
            end_mode,
            end_date,
            end_time,
        } => {
            let mut d = from;
            match unit {
                TimedIntervalUnit::Minute => {
                    d += chrono::Duration::minutes(every);
                }
                TimedIntervalUnit::Hour => {
                    d += chrono::Duration::hours(every);
                }
                TimedIntervalUnit::Day => {
                    apply_at_time(&mut d, &at_time);
                    if d.timestamp_millis() <= from_ms {
                        d += chrono::Duration::days(every);
                        apply_at_time(&mut d, &at_time);
                    }
                }
                TimedIntervalUnit::Week => {
                    apply_at_time(&mut d, &at_time);
                    if d.timestamp_millis() <= from_ms {
                        d += chrono::Duration::weeks(every);
                        apply_at_time(&mut d, &at_time);
                    }
                }
                TimedIntervalUnit::Month => {
                    apply_at_time(&mut d, &at_time);
                    if d.timestamp_millis() <= from_ms {
                        add_months_clamped(&mut d, every as i32);
                        apply_at_time(&mut d, &at_time);
                    }
                }
                TimedIntervalUnit::Year => {
                    apply_at_time(&mut d, &at_time);
                    if d.timestamp_millis() <= from_ms {
                        add_months_clamped(&mut d, every as i32 * 12);
                        apply_at_time(&mut d, &at_time);
                    }
                }
            }
            if matches!(end_mode, EndMode::OnDate) {
                if let Some(ref end) = end_date {
                    let (hour, minute) = end_time
                        .as_deref()
                        .map(clock_hour_minute)
                        .unwrap_or((23, 59));
                    let end_ms = crate::date::at_local_time(end, hour, minute)?;
                    if d.timestamp_millis() > end_ms {
                        return None;
                    }
                }
            }
            Some(d.timestamp_millis())
        }
    }
}

pub(super) fn clock_hour_minute(at_time: &str) -> (u32, u32) {
    let normalized = normalize_at_time(Some(at_time));
    let mut parts = normalized.split(':');
    let hour = parts.next().and_then(|p| p.parse().ok()).unwrap_or(9);
    let minute = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    (hour.min(23), minute.min(59))
}
