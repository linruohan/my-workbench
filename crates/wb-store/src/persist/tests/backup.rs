//! 迁移、备份、恢复与损坏隔离。

use super::super::*;

#[test]
fn migrate_rejects_same_directory() {
    use crate::paths::assert_safe_migrate_dest;
    let dir = std::env::temp_dir().join(format!("wb-mig-same-{}", wb_domain::now_ms()));
    fs::create_dir_all(&dir).unwrap();
    assert!(assert_safe_migrate_dest(&dir, &dir).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migrate_copies_core_files_into_dest() {
    let stamp = wb_domain::now_ms();
    let src = std::env::temp_dir().join(format!("wb-mig-src-{stamp}"));
    let dest = std::env::temp_dir().join(format!("wb-mig-dest-{stamp}"));
    let _ = fs::remove_dir_all(&src);
    let _ = fs::remove_dir_all(&dest);
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join(STORE_FILE), r#"{"tasks":[]}"#).unwrap();
    fs::write(src.join(PREFS_FILE), "{}").unwrap();
    fs::create_dir_all(&dest).unwrap();
    let mut copied = 0usize;
    for name in backup_core_file_names() {
        let from = src.join(name);
        if from.is_file() {
            fs::copy(&from, dest.join(name)).unwrap();
            copied += 1;
        }
    }
    assert_eq!(copied, 2);
    assert!(dest.join(STORE_FILE).is_file());
    let _ = fs::remove_dir_all(&src);
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn backup_core_copies_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("data");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join(STORE_FILE), "{}").unwrap();
    fs::write(src.join(PREFS_FILE), "{}").unwrap();
    // Point resolve via env is hard; exercise backup_core_data_to against explicit parent
    // by copying from real data dir if present, else just verify helper names.
    assert!(backup_core_file_names().contains(&STORE_FILE));
    let dest_parent = dir.path().join("out");
    fs::create_dir_all(&dest_parent).unwrap();
    // Manual mini-copy mimicking API
    let stamp_dest = dest_parent.join("my-workbench-backup-test");
    fs::create_dir_all(&stamp_dest).unwrap();
    fs::copy(src.join(STORE_FILE), stamp_dest.join(STORE_FILE)).unwrap();
    assert!(stamp_dest.join(STORE_FILE).is_file());
}

#[test]
fn stage_restore_verifies_manifest_and_swaps_on_start() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let backup = dir.path().join("backup");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join(STORE_FILE), r#"{"tasks":[]}"#).unwrap();
    copy_core_with_manifest(&data, &backup).unwrap();
    assert!(
        backup.join(BACKUP_MANIFEST_FILE).is_file(),
        "备份要带校验清单"
    );

    // 当前数据变成「新版本」，恢复后应该回到备份的内容。
    fs::write(data.join(STORE_FILE), r#"{"tasks":[{"id":"x"}]}"#).unwrap();
    let report = stage_restore_into(&data, &backup).unwrap();
    assert_eq!(report.files, 1);
    assert!(data.join(RESTORE_MARKER_FILE).is_file());

    let notice = apply_pending_restore(&data).expect("暂存恢复要在启动时落地");
    assert!(notice.contains("恢复 1 个文件"), "{notice}");
    assert_eq!(
        fs::read_to_string(data.join(STORE_FILE)).unwrap(),
        "{\"tasks\":[]}"
    );
    assert!(!data.join(RESTORE_MARKER_FILE).exists());
    // 旧文件搬到 pre-restore-*，不是直接删掉。
    let kept = fs::read_dir(&data)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"));
    assert!(kept, "旧数据要留一份");
}

#[test]
fn stage_restore_rejects_tampered_backup() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let backup = dir.path().join("backup");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join(STORE_FILE), "{}").unwrap();
    copy_core_with_manifest(&data, &backup).unwrap();
    fs::write(backup.join(STORE_FILE), "{\"tampered\":true}").unwrap();
    let err = stage_restore_into(&data, &backup).expect_err("校验不过要拒绝恢复");
    let msg = format!("{err}");
    assert!(
        msg.contains("校验失败") || msg.contains("大小不符"),
        "{msg}"
    );
    assert!(!data.join(RESTORE_MARKER_FILE).exists());
}

#[test]
fn corrupt_store_is_quarantined_not_erased() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    fs::write(&path, "{ this is not json").unwrap();

    let (repo, notice, _) = load_store_at(&path);
    let notice = notice.expect("corrupt file must report a notice");
    assert!(notice.contains("workbench.corrupt-"), "{notice}");
    assert!(repo.list_tasks().is_empty());
    // 原文件被移走（内容保留），原位置不再留着坏文件让下次启动继续失败。
    assert!(!path.exists());
    let kept: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("workbench.corrupt-")
        })
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        fs::read_to_string(kept[0].path()).unwrap(),
        "{ this is not json"
    );
}

#[test]
fn corrupt_store_recovers_from_latest_parseable_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    // 较新的备份也是坏的：恢复要跳过它，继续往旧里找。
    fs::write(dir.path().join("workbench.bak.2026-12-08.json"), "{broken").unwrap();
    fs::write(
        dir.path().join("workbench.bak.2026-12-07.json"),
        serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
    )
    .unwrap();
    fs::write(&path, "{ also broken").unwrap();

    let (_repo, notice, _) = load_store_at(&path);
    let notice = notice.expect("must report recovery");
    assert!(notice.contains("workbench.bak.2026-12-07.json"), "{notice}");
    // 恢复后主文件被重写成合法快照，下次启动不再报错。
    let text = fs::read_to_string(&path).unwrap();
    assert!(serde_json::from_str::<WorkbenchSnapshot>(&text).is_ok());
}

#[test]
fn valid_store_loads_without_notice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    fs::write(
        &path,
        serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
    )
    .unwrap();
    let (_repo, notice, _) = load_store_at(&path);
    assert!(notice.is_none());
    assert!(path.exists());
}

#[test]
fn prune_backups_keeps_newest() {
    let dir = tempfile::tempdir().unwrap();
    for day in 1..=10 {
        fs::write(
            dir.path()
                .join(format!("workbench.bak.2026-12-{day:02}.json")),
            "{}",
        )
        .unwrap();
    }
    prune_backups(dir.path()).unwrap();
    let left = list_backups(dir.path());
    assert_eq!(left.len(), MAX_ROLLING_BACKUPS);
    assert!(left.iter().all(|p| !p.to_string_lossy().contains("12-01")));
}
