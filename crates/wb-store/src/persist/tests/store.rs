//! 快照对端合并、磁盘回并与归档。

use super::super::*;
use super::snapshot_json;

#[test]
fn peer_file_merges_into_the_store_and_is_archived() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);

    // 本机：一条任务还在，一条已经删过（墓碑）。
    let mut local = crate::MemoryWorkbenchRepository::new();
    let keep = local.create_task("本机任务", None);
    let gone = local.create_task("本机删掉的", None);
    local.delete_task(&gone.id);
    fs::write(&path, snapshot_json(&local.export_snapshot())).unwrap();

    // 另一台机器：改了本机任务、带来了新任务、还留着本机删过的那条旧副本。
    let local_snap = local.export_snapshot();
    let mut edited = local_snap
        .tasks
        .iter()
        .find(|t| t.id == keep.id)
        .unwrap()
        .clone();
    edited.title = "另一台的标题".into();
    edited.updated_at += 1_000;
    let mut stale = wb_domain::create_task_draft("本机删掉的", None, None, 1);
    stale.id = gone.id.clone();
    stale.updated_at = 1;
    let mut fresh = wb_domain::create_task_draft("远端新增", None, None, 1);
    fresh.updated_at = crate::now_ms();
    let remote = WorkbenchSnapshot {
        tasks: vec![edited, stale, fresh],
        ..Default::default()
    };
    fs::write(dir.path().join(PEER_FILE), snapshot_json(&remote)).unwrap();

    let (repo, notice, read_failed) = load_store_at(&path);
    assert!(!read_failed);
    let notice = notice.expect("合并要给出提示");
    assert!(notice.contains("已合并"), "{notice}");
    let ids: Vec<_> = repo.list_tasks().into_iter().map(|t| t.title).collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids.iter().any(|title| title == "另一台的标题"));
    assert!(ids.iter().any(|title| title == "远端新增"));
    // 墓碑生效：另一台带回来的旧副本没有复活。
    assert!(!ids.iter().any(|title| title == "本机删掉的"));
    // 源文件改名留档，下次启动不再合并。
    assert!(!dir.path().join(PEER_FILE).exists());
    let archived = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(PEER_APPLIED_PREFIX)
        });
    assert!(archived, "peer 文件应改名为 peer-applied-*");
}

#[test]
fn broken_peer_file_is_set_aside_not_merged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    let repo = crate::MemoryWorkbenchRepository::new();
    fs::write(&path, snapshot_json(&repo.export_snapshot())).unwrap();
    fs::write(dir.path().join(PEER_FILE), "{ not json").unwrap();

    let (_, notice, _) = load_store_at(&path);
    let notice = notice.expect("坏文件要有提示");
    assert!(notice.contains("不是有效的工作台快照"), "{notice}");
    assert!(!dir.path().join(PEER_FILE).exists());
    let quarantined = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with(PEER_BAD_PREFIX));
    assert!(quarantined, "坏 peer 文件应改名到 peer-bad-*");
}

#[test]
fn merge_from_file_reports_conflicts_and_keeps_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    let mut repo = crate::MemoryWorkbenchRepository::new();
    let mut mine = repo.create_task("同版本不同内容", None);
    mine.updated_at = 1_000;
    repo.upsert_task(mine.clone());
    fs::write(&path, snapshot_json(&repo.export_snapshot())).unwrap();

    let mut theirs = mine.clone();
    theirs.title = "远端改的".into();
    let remote = WorkbenchSnapshot {
        tasks: vec![theirs],
        ..Default::default()
    };
    let src = dir.path().join("from-other.json");
    fs::write(&src, snapshot_json(&remote)).unwrap();

    let (report, conflict) = merge_snapshot_from_file(&mut repo, &src).unwrap();
    assert_eq!(report.conflicts.len(), 1, "{report:?}");
    let copy = conflict.expect("冲突要另存一份");
    assert!(copy.exists());
    assert_eq!(repo.get_task(&mine.id).unwrap().title, "同版本不同内容");
}

#[test]
fn loaded_disk_merge_keeps_disk_only_task() {
    let mut disk = MemoryWorkbenchRepository::new();
    let mut task = wb_domain::create_task_draft("磁盘上的新任务", None, None, 1);
    task.id = "task-disk-1".into();
    disk.upsert_task(task);

    let mut memory = MemoryWorkbenchRepository::new();
    assert!(
        merge_loaded_disk_into_repo(&mut memory, &disk),
        "读出的磁盘仓库并进内存后应出现磁盘独有任务"
    );
    assert!(memory.get_task("task-disk-1").is_some());
}

#[test]
fn stale_ui_snapshot_keeps_disk_only_task() {
    let dir = tempfile::tempdir().unwrap();
    let mut disk = MemoryWorkbenchRepository::new();
    let mut task = wb_domain::create_task_draft("磁盘上的新任务", None, None, 1);
    task.id = "task-disk-1".into();
    disk.upsert_task(task);
    save_snapshot_into(
        dir.path(),
        disk.export_snapshot(),
        disk.agent_messages_serial(),
    )
    .unwrap();

    // UI 内存副本还停在空库：直接落盘会把磁盘上的任务盖掉。
    let stale = MemoryWorkbenchRepository::new();
    let merged = reconcile_snapshot_with_disk(dir.path(), stale.export_snapshot_index_only());
    assert!(
        merged.tasks.iter().any(|task| task.id == "task-disk-1"),
        "保存前要把磁盘上多出来的任务并回来"
    );
}

#[test]
fn archive_done_tasks_writes_archive_and_records_tombstones() {
    let dir = tempfile::tempdir().unwrap();
    let mut repo = MemoryWorkbenchRepository::new();
    let mut old = repo.create_task("很久前完成的", None);
    old.is_done = true;
    old.done_on = Some(1_000);
    old.updated_at = 1_000;
    repo.upsert_task(old.clone());
    let kept = repo.create_task("还没做的", None);

    let report = archive_done_tasks_into(dir.path(), &mut repo, 10_000).unwrap();
    assert_eq!(report.archived, 1);
    let path = report.path.expect("archive path");
    assert!(path.starts_with(dir.path().join(ARCHIVE_DIR)));
    let text = fs::read_to_string(&path).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["tasks"][0]["title"], "很久前完成的");
    assert_eq!(report.bytes, text.len());
    // 归档出去的任务被删掉，并留了删除墓碑；没归档的还在。
    assert!(repo.get_task(&old.id).is_none());
    assert!(repo.get_task(&kept.id).is_some());
    assert!(
        repo.export_snapshot()
            .tombstones
            .iter()
            .any(|t| t.id == old.id)
    );
    // 没东西可归档时不建文件。
    let again = archive_done_tasks_into(dir.path(), &mut repo, 10_000).unwrap();
    assert_eq!(again.archived, 0);
    assert!(again.path.is_none());
}

#[test]
fn store_file_lock_can_be_reacquired_after_drop() {
    let dir = tempfile::tempdir().unwrap();
    {
        let _lock = StoreFileLock::acquire(dir.path()).unwrap();
        assert!(dir.path().join("workbench.lock").exists());
    }
    let _again = StoreFileLock::acquire(dir.path()).unwrap();
}
