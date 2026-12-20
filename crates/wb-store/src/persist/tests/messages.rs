//! 会话分片迁移、裁剪与备份。

use super::super::*;
use super::test_msg;

/// §5 的最后一条回归：子智能体保存自己的会话后，主进程对任务的改动仍要在盘上。
/// 两个“进程”用独立载入/保存模拟：子智能体写侧文件时用磁盘最新任务做快照，
/// 主进程之后只写索引，不重写会话。
#[test]
fn subagent_transcript_save_keeps_main_task_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);

    let mut main = MemoryWorkbenchRepository::new();
    let task = main.create_task("旧标题", None);
    let task_id = task.id.clone();
    save_snapshot_into(
        dir.path(),
        main.export_snapshot(),
        main.agent_messages_serial(),
    )
    .unwrap();

    // 主进程改标题：消息没变，只写索引，不碰侧文件。
    let mut edited = main.get_task(&task_id).unwrap().clone();
    edited.title = "主进程改过的标题".into();
    main.upsert_task(edited);
    save_snapshot_into(
        dir.path(),
        main.export_snapshot_index_only(),
        main.agent_messages_serial(),
    )
    .unwrap();

    // 子智能体进程：载入到的是最新任务标题，追加一条消息后整份保存。
    let (mut child, _, _) = load_store_at(&path);
    assert_eq!(child.get_task(&task_id).unwrap().title, "主进程改过的标题");
    child.upsert_agent_message(AgentMessage {
        id: "m-sub-1".into(),
        thread_id: "sub-thread".into(),
        role: wb_domain::AgentRole::Assistant,
        content: "子智能体写下的那一行".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        duration_ms: None,
        created_at: 1,
    });
    save_snapshot_into(
        dir.path(),
        child.export_snapshot(),
        child.agent_messages_serial(),
    )
    .unwrap();

    // 主进程（重新载入，会话代次与盘上一致）继续改任务，再存一次。
    let (mut main2, _, _) = load_store_at(&path);
    let mut edited = main2.get_task(&task_id).unwrap().clone();
    edited.title = "子智能体之后再改".into();
    main2.upsert_task(edited);
    save_snapshot_into(
        dir.path(),
        main2.export_snapshot_index_only(),
        main2.agent_messages_serial(),
    )
    .unwrap();

    let (final_repo, notice, _) = load_store_at(&path);
    assert!(notice.is_none(), "{notice:?}");
    assert_eq!(
        final_repo.get_task(&task_id).unwrap().title,
        "子智能体之后再改"
    );
    assert!(
        final_repo
            .list_agent_messages()
            .iter()
            .any(|m| m.id == "m-sub-1" && m.content == "子智能体写下的那一行"),
        "子智能体的会话记录要留在侧文件里"
    );
    // 主快照本身不带消息：只由侧文件存放，任务 tick 不会反复写它。
    let raw = fs::read_to_string(&path).unwrap();
    let snap: WorkbenchSnapshot = serde_json::from_str(&raw).unwrap();
    assert!(snap.agent_messages.is_empty());
}

#[test]
fn legacy_transcript_file_migrates_to_shards() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    let messages = vec![test_msg("m1", "t1", "旧单文件里的消息", 1)];
    fs::write(
        dir.path().join(AGENT_MESSAGES_FILE),
        serde_json::to_string(&AgentMessagesFile {
            messages: messages.clone(),
        })
        .unwrap(),
    )
    .unwrap();
    fs::write(
        &path,
        serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
    )
    .unwrap();

    let (loaded, notice, _) = load_store_at(&path);
    assert!(notice.is_none(), "{notice:?}");
    assert_eq!(loaded.list_agent_messages().len(), 1);
    // 加载即迁移：旧单文件改名留档，分片目录里出现对应会话的文件。
    let shard = dir
        .path()
        .join(AGENT_MESSAGES_DIR)
        .join(shard_file_name("t1"));
    assert!(shard.is_file(), "迁移后要写出会话分片");
    assert!(
        !dir.path().join(AGENT_MESSAGES_FILE).exists(),
        "旧单文件不能再留在原地被重复合并"
    );
    let archived = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("agent_messages.migrated-")
        });
    assert!(archived, "旧单文件要留档");

    let (reloaded, notice, _) = load_store_at(&path);
    assert!(notice.is_none(), "{notice:?}");
    assert_eq!(reloaded.messages_for_thread("t1").len(), 1);
    assert_eq!(
        reloaded.messages_for_thread("t1")[0].content,
        "旧单文件里的消息"
    );
}

#[test]
fn clearing_a_thread_removes_its_shard() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    let mut repo = MemoryWorkbenchRepository::new();
    repo.upsert_agent_message(test_msg("m1", "t1", "第一线程", 1));
    repo.upsert_agent_message(test_msg("m2", "t2", "第二线程", 2));
    save_snapshot_into(
        dir.path(),
        repo.export_snapshot_for_save(),
        repo.agent_messages_serial(),
    )
    .unwrap();
    let shard_dir = dir.path().join(AGENT_MESSAGES_DIR);
    let t1 = shard_dir.join(shard_file_name("t1"));
    let t2 = shard_dir.join(shard_file_name("t2"));
    assert!(t1.is_file() && t2.is_file());

    let (mut loaded, notice, _) = load_store_at(&path);
    assert!(notice.is_none(), "{notice:?}");
    loaded.clear_agent_messages("t1");
    save_snapshot_into(
        dir.path(),
        loaded.export_snapshot_for_save(),
        loaded.agent_messages_serial(),
    )
    .unwrap();
    assert!(!t1.exists(), "清空正文的会话分片要被删掉");
    assert!(t2.is_file(), "没改动的会话分片要保留");

    let (reloaded, notice, _) = load_store_at(&path);
    assert!(notice.is_none(), "{notice:?}");
    assert!(reloaded.messages_for_thread("t1").is_empty());
    assert_eq!(reloaded.messages_for_thread("t2").len(), 1);
}

#[test]
fn prune_old_messages_keeps_recent_and_syncs_shards() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STORE_FILE);
    let mut repo = MemoryWorkbenchRepository::new();
    repo.upsert_agent_message(test_msg("old", "t1", "很久以前", 100));
    repo.upsert_agent_message(test_msg("new", "t1", "刚刚", 10_000));
    save_snapshot_into(
        dir.path(),
        repo.export_snapshot_for_save(),
        repo.agent_messages_serial(),
    )
    .unwrap();

    let removed = repo.prune_agent_messages_before(5_000);
    assert_eq!(removed, 1);
    save_snapshot_into(
        dir.path(),
        repo.export_snapshot_for_save(),
        repo.agent_messages_serial(),
    )
    .unwrap();
    let (reloaded, notice, _) = load_store_at(&path);
    assert!(notice.is_none(), "{notice:?}");
    let kept = reloaded.messages_for_thread("t1");
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].content, "刚刚");
}

#[test]
fn backup_and_restore_include_transcript_shards() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let backup = dir.path().join("backup");
    fs::create_dir_all(&data).unwrap();
    let shard_dir = data.join(AGENT_MESSAGES_DIR);
    fs::create_dir_all(&shard_dir).unwrap();
    fs::write(data.join(STORE_FILE), r#"{"tasks":[]}"#).unwrap();
    let shard_name = shard_file_name("thread back up");
    fs::write(
        shard_dir.join(&shard_name),
        serde_json::to_string(&AgentMessagesShard {
            thread_id: "thread back up".into(),
            messages: vec![test_msg("m1", "thread back up", "要备份的会话", 1)],
        })
        .unwrap(),
    )
    .unwrap();

    copy_core_with_manifest(&data, &backup).unwrap();
    assert!(
        backup.join(AGENT_MESSAGES_DIR).join(&shard_name).is_file(),
        "手工备份要带上会话分片"
    );
    let manifest: BackupManifest =
        serde_json::from_str(&fs::read_to_string(backup.join(BACKUP_MANIFEST_FILE)).unwrap())
            .unwrap();
    assert!(
        manifest
            .files
            .iter()
            .any(|f| f.name == format!("{AGENT_MESSAGES_DIR}/{shard_name}")),
        "清单里要记录分片文件"
    );

    // 数据目录里的分片被改掉，恢复后回到备份版本。
    fs::write(
        shard_dir.join(&shard_name),
        "{\"threadId\":\"x\",\"messages\":[]}",
    )
    .unwrap();
    fs::write(data.join(STORE_FILE), "{\"tasks\":[{\"id\":\"x\"}]}").unwrap();
    let report = stage_restore_into(&data, &backup).unwrap();
    assert_eq!(report.files, 2);
    let notice = apply_pending_restore(&data).expect("恢复要在启动时落地");
    assert!(notice.contains("恢复 2 个文件"), "{notice}");
    let restored = fs::read_to_string(shard_dir.join(&shard_name)).unwrap();
    assert!(restored.contains("要备份的会话"), "{restored}");
    let kept = fs::read_dir(&data)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"));
    assert!(kept, "旧分片也要留一份");
}
