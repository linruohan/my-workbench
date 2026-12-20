use super::super::*;
use wb_domain::now_ms;

#[test]
fn notifications_are_capped_and_counted_without_cloning() {
    let mut repo = MemoryWorkbenchRepository::new();
    for i in 0..600 {
        repo.push_notification(NotificationKind::System, "t", &format!("body {i}"), None);
    }
    let all = repo.list_notifications();
    assert_eq!(all.len(), 500, "通知列表应有上限");
    // 新的在最前，裁掉的是最旧的。
    assert_eq!(all[0].body, "body 599");
    assert_eq!(repo.unread_count(), 500);
    let id = all[0].id.clone();
    repo.dismiss_notification(&id);
    assert_eq!(repo.unread_count(), 499);
}

#[test]
fn tag_count_matches_the_list_without_cloning_it() {
    let mut repo = MemoryWorkbenchRepository::new();
    assert_eq!(repo.tag_count(), 0);
    repo.create_tag("工作");
    repo.create_tag("紧急");
    // 同名重复创建不会多出来一条。
    repo.create_tag("工作");
    assert_eq!(repo.tag_count(), 2);
    assert_eq!(repo.tag_count(), repo.list_tags().len());
}

#[test]
fn pruned_notifications_drop_only_stale_rows() {
    let mut repo = MemoryWorkbenchRepository::new();
    let now = now_ms();
    let day = 24 * 60 * 60 * 1000i64;
    let mut push = |title: &str, age_days: i64, dismissed: bool| {
        let n = repo.push_notification(NotificationKind::System, title, "b", None);
        let stamp = now - age_days * day;
        if let Some(row) = repo.notifications.iter_mut().find(|r| r.id == n.id) {
            row.created_at = stamp;
            row.updated_at = stamp;
            if dismissed {
                row.status = NotificationStatus::Dismissed;
            }
        }
        n.id
    };
    push("old-dismissed", 10, true);
    let fresh_dismissed = push("fresh-dismissed", 1, true);
    push("old-open", 20, false);
    let very_old_open = push("very-old-open", 40, false);

    assert_eq!(repo.prune_notifications(now), 2);
    let left: Vec<String> = repo
        .list_notifications()
        .into_iter()
        .map(|n| n.title)
        .collect();
    assert!(left.iter().any(|title| title == "fresh-dismissed"));
    assert!(left.iter().any(|title| title == "old-open"));
    assert!(!left.iter().any(|title| title == "old-dismissed"));
    assert!(
        repo.list_notifications()
            .iter()
            .all(|n| n.id != very_old_open)
    );
    assert!(
        repo.list_notifications()
            .iter()
            .any(|n| n.id == fresh_dismissed)
    );
    // 第二次跑没有可扔的了。
    assert_eq!(repo.prune_notifications(now), 0);
}
