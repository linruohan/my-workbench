use super::super::*;
use wb_domain::{TimedSchedulePreset, create_task_draft, set_task_repeat_preset};

#[test]
fn upsert_clears_plan_day_when_time_is_set() {
    let mut repo = MemoryWorkbenchRepository::new();
    let mut task = create_task_draft("互斥", None, None, 1);
    task.due_day = Some("2026-01-02".into());
    task.due_with_time = Some(1_700_000_000_000);
    task.deadline_day = Some("2026-01-03".into());
    task.deadline_with_time = Some(1_700_000_100_000);
    repo.upsert_task(task.clone());
    let saved = repo.get_task(&task.id).expect("task");
    assert_eq!(saved.due_day, None);
    assert_eq!(saved.due_with_time, Some(1_700_000_000_000));
    assert_eq!(saved.deadline_day, None);
    assert_eq!(saved.deadline_with_time, Some(1_700_000_100_000));
}

#[test]
fn complete_repeat_task_rolls_forward() {
    let mut repo = MemoryWorkbenchRepository::new();
    let mut task = create_task_draft("日报", None, None, 1_700_000_000_000);
    set_task_repeat_preset(
        &mut task,
        Some(TimedSchedulePreset::Daily),
        1_700_000_000_000,
    )
    .unwrap();
    task.due_with_time = Some(1_700_000_000_000);
    let id = task.id.clone();
    repo.upsert_task(task);
    let done = repo.complete_task(&id).expect("complete");
    assert!(!done.is_done, "重复任务完成后应滚到下一次，而不是标死");
    assert!(done.due_with_time.unwrap() > 1_700_000_000_000);
    assert_eq!(done.completion_log.len(), 1);
}
