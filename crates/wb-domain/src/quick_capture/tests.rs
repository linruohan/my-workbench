use super::*;

#[test]
fn captures_today() {
    let r = parse_quick_capture("今天 写报告", 1_700_000_000_000, None);
    assert!(r.due_day.is_some());
    assert!(r.title.contains("写报告"));
}

#[test]
fn deadline_clock_stays_on_the_deadline() {
    let r = parse_quick_capture("截止明天 15:00 交报告 提前10分钟", 1_700_000_000_000, None);
    assert!(r.deadline_day.is_none());
    assert!(r.due_with_time.is_none());
    let due = r.deadline_with_time.expect("deadline clock");
    assert_eq!(r.deadline_remind_at, Some(due - 10 * 60_000));
    assert!(r.title.contains("交报告"));
    assert!(!r.title.contains("15:00"));

    let day_only = parse_quick_capture("截止明天 交报告", 1_700_000_000_000, None);
    assert!(day_only.deadline_day.is_some());
    assert!(day_only.deadline_with_time.is_none());

    let plan = parse_quick_capture("明天 15:00 写报告", 1_700_000_000_000, None);
    assert!(plan.due_with_time.is_some());
    assert!(plan.deadline_with_time.is_none());
}
