// 只点名需要的符号：`use super::*` 会把 `use gpui_kit::*` 里的 `test` 模块
// 也带进作用域，遮蔽 `#[test]` 属性展开时用到的 `test` crate（表现为
// `recursion limit reached while expanding #[test]`）。
use super::{WorkspaceEntry, WorkspacesFile, load_workspace_state_at, write_workspace_state_at};

fn temp_path(name: &str) -> std::path::PathBuf {
    // 并行测试可能在同一毫秒内开工，必须再加一个序号，否则两次
    // `temp_path` 会落到同一个目录，一个测试的先清掉另一个的文件。
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "wb-app-{}-{}-{seq}",
        std::process::id(),
        wb_domain::now_ms()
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
        .join(format!("missing-{}", wb_domain::now_ms()));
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

    let entry = WorkspaceEntry::new(missing.clone());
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
