use super::*;
use crate::now_ms;
use wb_domain::TombstoneKind;

#[test]
fn remote_stale_task_stays_deleted() {
    // A 删了任务，B 没删还留着一份旧副本。合并后它不能复活。
    let now = now_ms();
    let mut local = WorkbenchSnapshot {
        tasks: Vec::new(),
        tombstones: vec![tombstone(TombstoneKind::Task, "t1", now - 1_000)],
        ..Default::default()
    };
    let mut stale = task("旧任务", now - 5_000);
    stale.id = "t1".into();
    let remote = WorkbenchSnapshot {
        tasks: vec![stale],
        ..Default::default()
    };

    let report = merge_snapshot(&mut local, remote);
    assert!(local.tasks.is_empty(), "墓碑之后不该再出现");
    assert_eq!(report.added, 0);
    assert_eq!(report.removed, 0);
    // 墓碑并集保留下来，下一次合并仍然生效。
    assert_eq!(local.tombstones.len(), 1);
    assert_eq!(local.tombstones[0].deleted_at, now - 1_000);
}

#[test]
fn local_copy_is_removed_by_remote_tombstone() {
    let now = now_ms();
    let mut local = WorkbenchSnapshot::default();
    local.tasks.push(task("我这边还在", now - 5_000));
    let remote = WorkbenchSnapshot {
        tombstones: vec![tombstone(
            TombstoneKind::Task,
            &local.tasks[0].id,
            now - 1_000,
        )],
        ..Default::default()
    };

    let report = merge_snapshot(&mut local, remote);
    assert!(local.tasks.is_empty());
    assert_eq!(report.removed, 1);
}

#[test]
fn edited_after_deletion_wins_over_the_tombstone() {
    // 删除发生在 2000，但另一台机器在 3000 又改过它，说明用户把任务捞回来了。
    let now = now_ms();
    let mut local = WorkbenchSnapshot::default();
    let mut revived = task("改回来", now - 1_000);
    revived.id = "t9".into();
    local.tasks.push(revived);
    let remote = WorkbenchSnapshot {
        tombstones: vec![tombstone(TombstoneKind::Task, "t9", now - 5_000)],
        ..Default::default()
    };

    let report = merge_snapshot(&mut local, remote);
    assert_eq!(local.tasks.len(), 1, "删除之后的编辑要保留");
    assert_eq!(report.removed, 0);
}

#[test]
fn deleting_a_task_clears_its_order_and_tags() {
    let mut repo = crate::MemoryWorkbenchRepository::new();
    let task = repo.create_task("要删的", None);
    let mut snap = repo.export_snapshot();
    snap.today_order.push(task.id.clone());
    snap.task_tags.insert(task.id.clone(), vec!["tag-1".into()]);
    repo.import_snapshot(snap);

    repo.delete_task(&task.id);
    let snap = repo.export_snapshot();
    assert_eq!(snap.tasks.len(), 0);
    assert!(snap.today_order.is_empty());
    assert!(!snap.task_tags.contains_key(&task.id));
    assert_eq!(snap.tombstones.len(), 1);
    assert_eq!(snap.tombstones[0].kind, TombstoneKind::Task);
}

#[test]
fn tombstone_round_trips_through_import_export() {
    let mut repo = crate::MemoryWorkbenchRepository::new();
    let note = repo.create_note("草稿", "");
    repo.delete_note(&note.id);
    let snap = repo.export_snapshot();
    assert_eq!(snap.tombstones.len(), 1);

    let mut other = crate::MemoryWorkbenchRepository::new();
    other.import_snapshot(snap.clone());
    assert_eq!(other.export_snapshot().tombstones, snap.tombstones);
}
