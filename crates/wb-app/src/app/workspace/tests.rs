// 只点名需要的符号：`use super::*` 会把 `use gpui_kit::*` 里的 `test` 模块
// 也带进作用域，遮蔽 `#[test]` 属性展开时用到的 `test` crate（表现为
// `recursion limit reached while expanding #[test]`）。
use super::{
    WorkspaceEntry, WorkspaceSession, WorkspacesFile, load_workspace_session_snapshot,
    load_workspace_state_at, next_parallel_session_id, probe_root_online, write_workspace_state_at,
};

fn probed_entry(root: std::path::PathBuf) -> WorkspaceEntry {
    let mut entry = WorkspaceEntry::listed(root);
    entry.apply_online(probe_root_online(&entry.root));
    entry
}

fn temp_path(name: &str) -> std::path::PathBuf {
    // 并行测试可能在同一毫秒内开工，必须再加一个序号，否则两次
    // `temp_path` 会落到同一个目录，一个测试的先清掉另一个的文件。
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "wb-app-{}-{}-{seq}",
        std::process::id(),
        wb_store::now_ms()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn workspace_state_keeps_unreachable_roots() {
    let path = temp_path("workspaces.json");
    // 一个此刻肯定不存在的目录：模拟移动硬盘/网络盘没挂上。
    let missing = path
        .parent()
        .unwrap()
        .join(format!("missing-{}", wb_store::now_ms()));
    let text = serde_json::to_string(&WorkspacesFile {
        active: 0,
        roots: vec![missing.to_string_lossy().to_string()],
    })
    .unwrap();
    std::fs::write(&path, text).unwrap();

    let (roots, active) = load_workspace_state_at(&path);
    assert_eq!(active, 0);
    assert_eq!(roots, vec![missing.clone()]);
    assert!(path.exists(), "加载不得改写或删除工作区配置");

    let listed = WorkspaceEntry::listed(missing.clone());
    assert!(!listed.offline, "未探测前列出的条目先按可达处理");
    let entry = probed_entry(missing.clone());
    assert!(entry.offline);
    assert!(entry.sessions.is_empty());
    assert!(
        !missing.join(".hadron").exists(),
        "不可达路径上不能建 .hadron"
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn workspace_state_writes_atomically() {
    let path = temp_path("workspaces.json");
    let roots = vec!["C:/a".to_string(), "C:/b".to_string()];
    write_workspace_state_at(&path, &roots, 1).unwrap();
    assert!(
        !path.with_extension("json.tmp").exists(),
        "临时文件应已改名"
    );

    let (loaded, active) = load_workspace_state_at(&path);
    assert_eq!(active, 1);
    assert_eq!(loaded.len(), 2);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn corrupt_workspace_state_is_quarantined() {
    let path = temp_path("workspaces.json");
    std::fs::write(&path, "{ not json").unwrap();

    let (roots, active) = load_workspace_state_at(&path);
    assert!(roots.is_empty());
    assert_eq!(active, 0);
    assert!(!path.exists(), "坏文件应被改名留档，不能留在原位被覆盖");
    let quarantined = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("workspaces.corrupt-")
        });
    assert!(quarantined);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn workspace_entry_new_does_not_scan_sessions() {
    let root = temp_path("repo");
    let session_dir = root
        .join(".hadron")
        .join("sessions")
        .join("20260101_000000");
    std::fs::create_dir_all(&session_dir).unwrap();
    std::fs::write(session_dir.join("field.jsonl"), "").unwrap();
    let mut entry = probed_entry(root.clone());
    assert!(
        entry.sessions.is_empty(),
        "构造工作区时不扫会话目录，留给启动后的同步或后台读取"
    );
    assert!(!entry.sessions_loaded, "构造后还没读过会话目录");
    entry.reload_sessions();
    assert!(entry.sessions_loaded);
    assert_eq!(entry.sessions.len(), 1);
    assert_eq!(entry.sessions[0].id, "20260101_000000");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn stale_session_snapshot_does_not_overwrite_reload() {
    let root = temp_path("repo");
    std::fs::create_dir_all(root.join(".hadron").join("sessions")).unwrap();
    let mut entry = probed_entry(root.clone());
    entry.reload_sessions();
    let stale_gen = entry.sessions_list_gen;
    entry.reload_sessions();
    let snapshot = load_workspace_session_snapshot(
        &entry.sessions_dir(),
        &entry.archived_ids_path(),
        &entry.field_path(),
    );
    assert!(
        !entry.apply_session_snapshot_if_current(stale_gen, snapshot),
        "同步刷新之后，过期的后台投影不得写回左栏"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn archived_ids_after_toggles_one_session() {
    let root = temp_path("repo");
    std::fs::create_dir_all(root.join(".hadron").join("sessions")).unwrap();
    let mut entry = probed_entry(root.clone());
    entry.sessions = vec![WorkspaceSession {
        id: "s1".into(),
        label: "一".into(),
    }];
    entry.archived_ids = Some(Vec::new());
    assert_eq!(entry.archived_ids_after("s1", true), vec!["s1".to_string()]);
    entry.archived_ids = Some(vec!["s1".into()]);
    assert!(entry.archived_ids_after("s1", false).is_empty());
    assert!(WorkspaceEntry::deletable_session_id("s1"));
    assert!(!WorkspaceEntry::deletable_session_id("active"));
    assert!(!WorkspaceEntry::deletable_session_id("../x"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn next_parallel_session_id_suffixes_taken_names() {
    let taken = |id: &str| id == "20261224_210000" || id == "20261224_210000_1";
    assert_eq!(
        next_parallel_session_id("20261224_210000", &taken),
        "20261224_210000_2"
    );
    assert_eq!(
        next_parallel_session_id("20261224_210001", &taken),
        "20261224_210001"
    );
}
