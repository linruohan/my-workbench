use super::*;
use crate::{EndMode, TimedIntervalUnit, TimedSchedulePreset};
use chrono::{Local, Timelike};

#[test]
fn once_schedule_returns_at() {
    let s = TimedSchedule::Once { at: 123 };
    assert_eq!(compute_next_run_at(&s, 0), Some(123));
}

#[test]
fn label_none() {
    assert_eq!(timed_schedule_label(None), "未设置计划");
}

#[test]
fn custom_schedule_next_run() {
    let s = make_custom_schedule(2, TimedIntervalUnit::Day, "09:00");
    let next = compute_next_run_at(&s, 1_700_000_000_000);
    assert!(next.is_some());
    assert!(next.unwrap() > 1_700_000_000_000);
}

#[test]
fn weekly_keeps_a_later_slot_today() {
    let now = Local::now();
    if now.hour() >= 22 {
        return;
    }
    let at = format!("{:02}:00", now.hour() + 1);
    let schedule = make_preset_schedule(TimedSchedulePreset::Weekly, &at);
    let next = compute_next_run_at(&schedule, now.timestamp_millis()).unwrap();
    let delta = next - now.timestamp_millis();
    assert!(delta > 0);
    assert!(delta < 3 * 60 * 60 * 1000, "delta={delta}");
}

#[test]
fn once_clock_rolls_to_tomorrow_after_the_slot() {
    let morning = Local::now()
        .with_hour(8)
        .and_then(|d| d.with_minute(0))
        .and_then(|d| d.with_second(0))
        .and_then(|d| d.with_nanosecond(0))
        .unwrap();
    let later_today = once_at_from_clock(morning.timestamp_millis(), "09:00");
    assert!(later_today > morning.timestamp_millis());
    assert!(later_today - morning.timestamp_millis() < 2 * 60 * 60 * 1000);

    let evening = morning.with_hour(18).unwrap();
    let tomorrow = once_at_from_clock(evening.timestamp_millis(), "09:00");
    assert!(tomorrow - evening.timestamp_millis() > 12 * 60 * 60 * 1000);
}

#[test]
fn custom_end_date_is_kept_only_when_valid() {
    let open = make_custom_schedule_ending(1, TimedIntervalUnit::Day, "09:00", Some("nope"), None);
    match open {
        TimedSchedule::Custom {
            end_mode, end_date, ..
        } => {
            assert_eq!(end_mode, EndMode::Never);
            assert!(end_date.is_none());
        }
        other => panic!("expected custom, got {other:?}"),
    }
    let closed = make_custom_schedule_ending(
        1,
        TimedIntervalUnit::Week,
        "08:30",
        Some("2026-12-31"),
        Some("18:00"),
    );
    match closed {
        TimedSchedule::Custom {
            end_mode,
            end_date,
            end_time,
            ..
        } => {
            assert_eq!(end_mode, EndMode::OnDate);
            assert_eq!(end_date.as_deref(), Some("2026-12-31"));
            assert_eq!(end_time.as_deref(), Some("18:00"));
        }
        other => panic!("expected custom, got {other:?}"),
    }
}

#[test]
fn custom_end_time_drops_a_later_slot() {
    let schedule = make_custom_schedule_ending(
        1,
        TimedIntervalUnit::Day,
        "09:00",
        Some("2026-11-22"),
        Some("10:00"),
    );
    let before = crate::date::at_local_time("2026-11-22", 8, 0).unwrap();
    let next = compute_next_run_at(&schedule, before).unwrap();
    assert_eq!(
        next,
        crate::date::at_local_time("2026-11-22", 9, 0).unwrap()
    );
    let after = crate::date::at_local_time("2026-11-22", 11, 0).unwrap();
    assert_eq!(compute_next_run_at(&schedule, after), None);
}

#[test]
fn once_uses_the_chosen_day_and_clock() {
    let schedule = make_once_on_day("2026-12-01", "15:30", 0);
    match schedule {
        TimedSchedule::Once { at } => {
            assert_eq!(
                at,
                crate::date::at_local_time("2026-12-01", 15, 30).unwrap()
            );
        }
        other => panic!("expected once, got {other:?}"),
    }
}

#[test]
fn enabling_stale_task_schedules_a_future_slot() {
    let now = Local::now().timestamp_millis();
    let mut task = create_timed_task_draft(
        Some("日报"),
        Some("hi"),
        Some(make_preset_schedule(TimedSchedulePreset::Daily, "09:00")),
        Some(now - 86_400_000),
    );
    task.enabled = false;
    task.next_run_at = Some(now - 3_600_000);
    let on = set_timed_task_enabled(&task, true, now);
    assert!(on.enabled);
    assert!(on.next_run_at.is_some_and(|next| next > now));
    assert_eq!(on.last_run_at, task.last_run_at);
}

#[test]
fn display_order_puts_missed_before_disabled() {
    let now = 1_700_000_000_000;
    let mut missed = create_timed_task_draft(Some("错过"), None, None, Some(1));
    missed.enabled = true;
    missed.next_run_at = Some(now - 10 * 60 * 1000);
    let mut disabled = create_timed_task_draft(Some("停用"), None, None, Some(2));
    disabled.enabled = false;
    disabled.next_run_at = Some(now - 10 * 60 * 1000);
    let ordered = timed_tasks_in_display_order(&[disabled, missed], now);
    assert_eq!(ordered[0].title, "错过");
    assert_eq!(timed_run_state(&ordered[0], now), TimedRunState::Missed);
    assert_eq!(timed_run_state_label(TimedRunState::Soon), "即将到期");
}

#[test]
fn borrowed_display_order_matches_the_cloned_one() {
    let now = 1_700_000_000_000;
    let mut tasks = Vec::new();
    for (index, offset) in [600_000i64, -600_000, 60_000, 3_600_000, 0]
        .into_iter()
        .enumerate()
    {
        let mut task = create_timed_task_draft(
            Some(&format!("任务{index}")),
            None,
            None,
            Some(index as i64 * 10),
        );
        task.enabled = index != 3;
        task.next_run_at = (offset != 0).then_some(now + offset);
        tasks.push(task);
    }
    let ordered = timed_tasks_in_display_order(&tasks, now);
    let indices = timed_order_indices(&tasks, now);
    let borrowed: Vec<TimedTask> = indices.iter().map(|&i| tasks[i].clone()).collect();
    assert_eq!(
        ordered.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        borrowed.iter().map(|t| t.id.as_str()).collect::<Vec<_>>()
    );
    assert_eq!(indices.len(), tasks.len());
    assert!(indices.iter().all(|&i| i < tasks.len()));
}
