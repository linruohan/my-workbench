use super::*;
use crate::TimedSchedule;
use crate::TimedSchedulePreset;

#[test]
fn groups_planner_by_day() {
    let mut a = create_task_draft("a", None, None, Some(1));
    a.due_day = Some("2026-01-02".into());
    let mut b = create_task_draft("b", None, None, Some(2));
    b.due_day = Some("2026-01-01".into());
    let mut c = create_task_draft("c", None, None, Some(3));
    c.due_day = Some("2026-01-01".into());
    let sorted: Vec<Task> = select_planner_tasks(&[a.clone(), b.clone(), c.clone()])
        .into_iter()
        .cloned()
        .collect();
    let groups = group_tasks_by_plan_day(&sorted);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].0, "2026-01-01");
    assert_eq!(groups[0].1.len(), 2);
    assert_eq!(groups[1].0, "2026-01-02");
}

#[test]
fn timer_sleep_gap_only_credits_one_tick() {
    // 正常 15 秒一次 checkpoint：照实计入。
    assert_eq!(clamp_timer_elapsed(15_000), 15_000);
    // UI 线程被长操作卡住 40 秒仍在正常范围内。
    assert_eq!(clamp_timer_elapsed(40_000), 40_000);
    // 合盖 8 小时不是工时，只补一个 tick。
    assert_eq!(
        clamp_timer_elapsed(8 * 60 * 60 * 1000),
        TIMER_SLEEP_CREDIT_MS
    );
    // 时钟被往回调：不记负数。
    assert_eq!(clamp_timer_elapsed(-5_000), 0);
}

#[test]
fn today_member_overdue() {
    let mut t = create_task_draft("x", None, None, Some(1));
    t.due_day = Some("2020-01-01".into());
    assert!(is_today_member(&t, "2026-01-01"));
    t.is_done = true;
    assert!(!is_today_member(&t, "2026-01-01"));
}

#[test]
fn normalize_prefers_plan_time_over_day() {
    let mut task = create_task_draft("x", None, None, Some(1));
    task.due_day = Some("2026-01-02".into());
    task.due_with_time = Some(1_700_000_000_000);
    task.deadline_day = Some("2026-01-03".into());
    task.deadline_with_time = Some(1_700_000_100_000);
    normalize_task_schedule(&mut task);
    assert_eq!(task.due_day, None);
    assert_eq!(task.due_with_time, Some(1_700_000_000_000));
    assert_eq!(task.deadline_day, None);
    assert_eq!(task.deadline_with_time, Some(1_700_000_100_000));
}

#[test]
fn advance_daily_repeat_reopens() {
    let mut t = create_task_draft("日报", None, None, Some(1_700_000_000_000));
    set_task_repeat_preset(&mut t, Some(TimedSchedulePreset::Daily)).unwrap();
    t.due_with_time = Some(1_700_000_000_000);
    t.remind_at = Some(1_700_000_000_000 - 10 * 60_000);
    assert!(try_advance_repeat(&mut t, 1_700_000_000_000));
    assert!(!t.is_done);
    let next = t.due_with_time.unwrap();
    assert!(next > 1_700_000_000_000);
    assert_eq!(t.remind_at, Some(next - 10 * 60_000));
}

#[test]
fn late_completion_advances_past_today() {
    // 计划日是一周前，今天才勾完：下一次必须落在未来，否则刚完成就变逾期。
    let day = 24 * 60 * 60 * 1000i64;
    let planned = 1_700_000_000_000i64;
    let now = planned + 7 * day;
    let mut t = create_task_draft("日报", None, None, Some(planned));
    set_task_repeat_preset(&mut t, Some(TimedSchedulePreset::Daily)).unwrap();
    t.due_with_time = Some(planned);
    assert!(try_advance_repeat(&mut t, now));
    let next = t.due_with_time.expect("next occurrence");
    assert!(next > now, "next={next} now={now}");
    assert!(
        next - now <= 2 * day,
        "应该推到最近的一档，而不是只往后推一天"
    );
    assert_eq!(t.completion_log.len(), 1, "重复任务完成要留痕");
    assert_eq!(t.completion_log[0].done_at, now);
}

#[test]
fn midnight_repeat_stays_timed() {
    // 每天 00:00 的重复任务完成后仍是 00:00，不该被降级成全天。
    let day = 24 * 60 * 60 * 1000i64;
    let planned = crate::date::at_local_time("2026-01-02", 0, 0).expect("local midnight");
    let now = planned + 1;
    let mut t = create_task_draft("零点任务", None, None, Some(planned));
    set_task_repeat_preset(&mut t, Some(TimedSchedulePreset::Daily)).unwrap();
    t.due_with_time = Some(planned);
    assert!(try_advance_repeat(&mut t, now));
    let next = t.due_with_time.expect("下一次仍应带时刻");
    assert!(next > now);
    assert!(next - planned <= day + 1);
    assert_eq!(t.due_day, None::<String>, "不应变成全天任务");
}

#[test]
fn early_completion_keeps_schedule_anchor() {
    // 提前勾完不该跳过下一次：锚点仍是原计划日。
    let day = 24 * 60 * 60 * 1000i64;
    let planned = 1_700_000_000_000i64;
    let now = planned - 6 * 60 * 60 * 1000;
    let mut t = create_task_draft("日报", None, None, Some(planned));
    set_task_repeat_preset(&mut t, Some(TimedSchedulePreset::Daily)).unwrap();
    t.due_with_time = Some(planned);
    assert!(try_advance_repeat(&mut t, now));
    let next = t.due_with_time.expect("next occurrence");
    assert!(next > planned && next - planned <= day + 1);
}

#[test]
fn calendar_buckets_overdue_and_columns() {
    let cols = vec![
        "2026-11-21".into(),
        "2026-11-22".into(),
        "2026-11-23".into(),
    ];
    let mut overdue = create_task_draft("旧", None, None, Some(1));
    overdue.due_day = Some("2026-11-20".into());
    let mut today = create_task_draft("今", None, None, Some(2));
    today.due_day = Some("2026-11-21".into());
    let mut later = create_task_draft("后", None, None, Some(3));
    later.due_day = Some("2026-11-23".into());
    let mut far = create_task_draft("远", None, None, Some(4));
    far.due_day = Some("2026-12-01".into());
    let (ov, buckets) = bucket_tasks_for_calendar(&[overdue, today, later, far], &cols);
    assert_eq!(ov.len(), 1);
    assert_eq!(ov[0].title, "旧");
    assert_eq!(buckets[0].len(), 1);
    assert_eq!(buckets[0][0].title, "今");
    assert!(buckets[1].is_empty());
    assert_eq!(buckets[2].len(), 1);
    assert_eq!(buckets[2][0].title, "后");
}

#[test]
fn plan_chip_and_overdue_use_plan_day() {
    let mut task = create_task_draft("写报告", None, None, Some(1));
    task.due_day = Some("2026-11-22".into());
    assert_eq!(
        format_plan_chip(&task, "2026-11-22").as_deref(),
        Some("今天")
    );
    assert_eq!(
        format_plan_chip(&task, "2026-11-21").as_deref(),
        Some("明天")
    );
    assert!(task_is_overdue(&task, "2026-11-23"));
    assert!(!task_is_overdue(&task, "2026-11-22"));
    task.deadline_day = Some("2026-11-23".into());
    task.remind_at = Some(1);
    task.deadline_remind_at = Some(2);
    let remind = format_remind_chip(&task, "2026-11-22").unwrap_or_default();
    assert!(remind.contains("提醒 "));
    assert!(remind.contains("截止提醒 "));
    assert_eq!(
        format_deadline_chip(&task, "2026-11-22").as_deref(),
        Some("截止 明天")
    );
}

#[test]
fn child_counts_and_spent_label() {
    let parent = create_task_draft("父", None, None, Some(1));
    let mut done = create_task_draft("甲", None, Some(&parent.id), Some(2));
    done.is_done = true;
    let open = create_task_draft("乙", None, Some(&parent.id), Some(3));
    let open_id = open.id.clone();
    let tasks = [parent.clone(), done, open];
    assert_eq!(task_child_counts(&tasks, &parent.id), (1, 2));
    assert!(task_has_children(&tasks, &parent.id));
    assert!(!task_has_children(&tasks, &open_id));
    assert_eq!(format_spent_label(0), "");
    assert_eq!(format_spent_label(5 * 60_000), "5 分钟");
    assert_eq!(format_spent_label(65 * 60_000), "1 小时 5 分");
}

#[test]
fn child_index_matches_per_row_counts() {
    let parent = create_task_draft("父", None, None, Some(1));
    let mut done = create_task_draft("甲", None, Some(&parent.id), Some(2));
    done.is_done = true;
    let later = create_task_draft("乙", None, Some(&parent.id), Some(3));
    let orphan = create_task_draft("丙", None, None, Some(4));
    let tasks = [parent.clone(), later, done, orphan];

    let index = child_index(&tasks);
    let kids = index.get(parent.id.as_str()).expect("parent has kids");
    assert_eq!(kids.len(), 2);
    // 子任务按 created_at 升序
    assert!(kids[0].created_at <= kids[1].created_at);

    let counts = child_counts_by_parent(&tasks);
    for task in &tasks {
        let expected = task_child_counts(&tasks, &task.id);
        assert_eq!(
            counts.get(task.id.as_str()).copied().unwrap_or((0, 0)),
            expected
        );
    }
}

#[test]
fn today_selection_follows_manual_order_then_created_at() {
    let mut a = create_task_draft("a", None, None, Some(1));
    a.due_day = Some("2026-11-22".into());
    let mut b = create_task_draft("b", None, None, Some(2));
    b.due_day = Some("2026-11-22".into());
    let mut c = create_task_draft("c", None, None, Some(3));
    c.due_day = Some("2026-11-22".into());
    let tasks = vec![a.clone(), b.clone(), c.clone()];
    let order = vec![c.id.clone(), a.id.clone()];
    let selected = select_today_tasks(&tasks, "2026-11-22", &order)
        .into_iter()
        .map(|t| t.title.clone())
        .collect::<Vec<_>>();
    // 手动排序优先，未入序的按 created_at 排到后面
    assert_eq!(selected, vec!["c", "a", "b"]);
}

#[test]
fn repeat_preset_keeps_existing_clock() {
    let mut task = create_task_draft("日报", None, None, Some(1));
    task.due_with_time = crate::date::at_local_time("2026-11-22", 18, 30);
    set_task_repeat_preset(&mut task, Some(TimedSchedulePreset::Daily)).unwrap();
    let schedule = parse_repeat_schedule(task.repeat_cfg_id.as_deref().unwrap()).unwrap();
    match schedule {
        TimedSchedule::Preset { at_time, .. } => assert_eq!(at_time, "18:30"),
        other => panic!("expected preset, got {other:?}"),
    }
    assert_eq!(task_repeat_preset(&task), Some(TimedSchedulePreset::Daily));
}

#[test]
fn day_schedule_splits_all_day_and_hours() {
    let day = "2026-11-21";
    let mut all = create_task_draft("整天", None, None, Some(1));
    all.due_day = Some(day.into());
    let mut timed = create_task_draft("开会", None, None, Some(2));
    timed.due_with_time = crate::date::at_local_time(day, 10, 30);
    let mut early = create_task_draft("早", None, None, Some(3));
    early.due_with_time = crate::date::at_local_time(day, 3, 0);
    let (ad, hours) = bucket_tasks_for_day_schedule(&[all, timed, early], day);
    assert_eq!(ad.len(), 1);
    assert_eq!(ad[0].title, "整天");
    let h10 = hours.iter().find(|(h, _)| *h == 10).unwrap();
    assert_eq!(h10.1.len(), 1);
    assert_eq!(h10.1[0].title, "开会");
    let h6 = hours.iter().find(|(h, _)| *h == 6).unwrap();
    assert_eq!(h6.1.len(), 1);
    assert_eq!(h6.1[0].title, "早");
}
