use super::*;
use crate::now_ms;
use wb_domain::TaskCompletion;

#[test]
fn newer_remote_task_wins_but_work_time_accumulates() {
    let mut local = WorkbenchSnapshot::default();
    let mut mine = task("写周报", 1000);
    mine.time_spent = 3_600_000;
    mine.time_spent_on_day
        .insert("2026-12-11".into(), 1_800_000);
    local.tasks.push(mine.clone());

    let mut theirs = mine.clone();
    theirs.title = "写周报（改）".into();
    theirs.updated_at = 2000;
    theirs.time_spent = 5_400_000;
    theirs
        .time_spent_on_day
        .insert("2026-12-11".into(), 900_000);
    theirs
        .time_spent_on_day
        .insert("2026-12-12".into(), 600_000);
    let remote = WorkbenchSnapshot {
        tasks: vec![theirs],
        ..Default::default()
    };

    let report = merge_snapshot(&mut local, remote);
    assert_eq!(report.updated, 1);
    assert!(report.is_clean());
    let merged = &local.tasks[0];
    assert_eq!(merged.title, "写周报（改）");
    // 用时取大，不是跟着胜者走：另一台机器的半小时不能丢。
    assert_eq!(merged.time_spent, 5_400_000);
    assert_eq!(merged.time_spent_on_day["2026-12-11"], 1_800_000);
    assert_eq!(merged.time_spent_on_day["2026-12-12"], 600_000);
}

#[test]
fn same_version_different_content_is_a_conflict_and_keeps_local() {
    let mut local = WorkbenchSnapshot::default();
    local.tasks.push(task("本地版", 1000));
    let mut remote_task = task("远端版", 1000);
    remote_task.id = local.tasks[0].id.clone();
    let remote = WorkbenchSnapshot {
        tasks: vec![remote_task],
        ..Default::default()
    };

    let report = merge_snapshot(&mut local, remote);
    assert_eq!(report.kept_local, 1);
    assert_eq!(report.conflicts.len(), 1);
    assert!(report.conflicts[0].starts_with("task:"));
    assert_eq!(local.tasks[0].title, "本地版");
}

#[test]
fn completion_log_unions_by_time() {
    let mut local = WorkbenchSnapshot::default();
    let mut mine = task("值日", 1000);
    mine.completion_log = vec![
        TaskCompletion {
            done_at: 100,
            day: "2026-12-10".into(),
            time_spent: 0,
        },
        TaskCompletion {
            done_at: 200,
            day: "2026-12-11".into(),
            time_spent: 0,
        },
    ];
    local.tasks.push(mine.clone());

    let mut theirs = mine.clone();
    theirs.updated_at = 2000;
    theirs.completion_log = vec![
        TaskCompletion {
            done_at: 200,
            day: "2026-12-11".into(),
            time_spent: 0,
        },
        TaskCompletion {
            done_at: 300,
            day: "2026-12-12".into(),
            time_spent: 0,
        },
    ];
    let report = merge_snapshot(
        &mut local,
        WorkbenchSnapshot {
            tasks: vec![theirs],
            ..Default::default()
        },
    );
    assert!(report.is_clean());
    let done: Vec<i64> = local.tasks[0]
        .completion_log
        .iter()
        .map(|c| c.done_at)
        .collect();
    assert_eq!(done, vec![100, 200, 300]);
}

#[test]
fn orders_union_with_local_first() {
    let mut local = WorkbenchSnapshot {
        today_order: vec!["a".into(), "b".into()],
        ..Default::default()
    };
    local.board_order.insert("today".into(), vec!["x".into()]);
    let remote = WorkbenchSnapshot {
        today_order: vec!["b".into(), "c".into()],
        board_order: HashMap::from([("today".to_string(), vec!["y".to_string()])]),
        ..Default::default()
    };
    merge_snapshot(&mut local, remote);
    assert_eq!(local.today_order, vec!["a", "b", "c"]);
    assert_eq!(local.board_order["today"], vec!["x", "y"]);
}

#[test]
fn untimed_entities_union_and_report_conflicts() {
    let mut local = WorkbenchSnapshot::default();
    local.tags.push(wb_domain::Tag {
        id: "t1".into(),
        title: "工作".into(),
        color: None,
    });
    let remote = WorkbenchSnapshot {
        tags: vec![
            wb_domain::Tag {
                id: "t1".into(),
                title: "工作".into(),
                color: None,
            },
            wb_domain::Tag {
                id: "t2".into(),
                title: "生活".into(),
                color: None,
            },
        ],
        ..Default::default()
    };
    let report = merge_snapshot(&mut local, remote);
    assert_eq!(report.added, 1);
    assert_eq!(report.kept_local, 1);
    assert!(report.is_clean());
    assert_eq!(local.tags.len(), 2);

    // 同 id 不同颜色：没有时间戳可判胜负，记冲突、保留本地。
    let mut other = WorkbenchSnapshot::default();
    other.tags.push(wb_domain::Tag {
        id: "t1".into(),
        title: "工作".into(),
        color: Some("#ff0000".into()),
    });
    let report = merge_snapshot(&mut local, other);
    assert_eq!(report.conflicts, vec!["tag:t1".to_string()]);
    assert!(
        local
            .tags
            .iter()
            .find(|t| t.id == "t1")
            .unwrap()
            .color
            .is_none()
    );
}

#[test]
fn notifications_merge_and_stay_capped() {
    let mut local = WorkbenchSnapshot::default();
    for i in 0..300 {
        local.notifications.push(wb_domain::AppNotification {
            id: format!("n{i}"),
            kind: wb_domain::NotificationKind::System,
            title: format!("本地 {i}"),
            body: String::new(),
            ref_type: None,
            ref_id: None,
            fire_at: i,
            status: wb_domain::NotificationStatus::Delivered,
            snooze_until: None,
            created_at: i,
            updated_at: i,
        });
    }
    let mut remote = Vec::new();
    for i in 300..800 {
        remote.push(wb_domain::AppNotification {
            id: format!("n{i}"),
            kind: wb_domain::NotificationKind::System,
            title: format!("远端 {i}"),
            body: String::new(),
            ref_type: None,
            ref_id: None,
            fire_at: i,
            status: wb_domain::NotificationStatus::Delivered,
            snooze_until: None,
            created_at: i,
            updated_at: i + 1,
        });
    }
    let report = merge_snapshot(
        &mut local,
        WorkbenchSnapshot {
            notifications: remote,
            ..Default::default()
        },
    );
    assert!(report.added >= 400);
    assert_eq!(local.notifications.len(), 500);
    // 上限裁掉的是最旧的：本地 0..299 全被裁，留下 300..799。
    assert_eq!(local.notifications[0].created_at, 300);
    let _ = now_ms();
}
