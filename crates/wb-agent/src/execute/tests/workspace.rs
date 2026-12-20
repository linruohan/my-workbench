//! 工作区读写、终端、MCP 与依赖探测。

use super::super::*;
use serde_json::json;

#[test]
fn glob_grep_str_replace_and_ui_open() {
    let dir = std::env::temp_dir().join(format!("wb-agent-glob-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("hello.rs");
    std::fs::write(&file, "fn main() { println!(\"gap\"); }\n").unwrap();
    let mut repo = MemoryWorkbenchRepository::default();
    let root = dir.to_string_lossy().to_string();

    let g = execute_tool(
        &mut repo,
        "glob",
        &json!({ "pattern": "*.rs" }),
        Some(&root),
    )
    .unwrap();
    assert!(g.ok);
    assert!(g.content.contains("hello.rs"));

    let hits = execute_tool(&mut repo, "grep", &json!({ "pattern": "gap" }), Some(&root)).unwrap();
    assert!(hits.ok);
    assert!(hits.content.contains("gap"));

    let blocked = execute_tool(
        &mut repo,
        "str_replace",
        &json!({
            "path": "hello.rs",
            "oldString": "gap",
            "newString": "done"
        }),
        Some(&root),
    )
    .unwrap();
    assert!(!blocked.ok);
    assert!(blocked.content.contains("FS_NOT_OBSERVED"));

    let _ = execute_tool(
        &mut repo,
        "read",
        &json!({ "path": "hello.rs" }),
        Some(&root),
    )
    .unwrap();

    let edited = execute_tool(
        &mut repo,
        "str_replace",
        &json!({
            "path": "hello.rs",
            "oldString": "gap",
            "newString": "done"
        }),
        Some(&root),
    )
    .unwrap();
    assert!(edited.ok);
    assert!(std::fs::read_to_string(&file).unwrap().contains("done"));

    let nav = execute_tool(&mut repo, "ui_open", &json!({ "view": "今日" }), None).unwrap();
    assert!(nav.ok);
    assert_eq!(nav.open_view.as_deref(), Some("today"));

    let patch = execute_tool(
            &mut repo,
            "apply_patch",
            &json!({
                "patch": "*** Begin Patch\n*** Add File: new.txt\n+alpha\n*** Update File: hello.rs\n@@\n-fn main() { println!(\"done\"); }\n+fn main() { println!(\"patched\"); }\n*** End Patch\n"
            }),
            Some(&root),
        )
        .unwrap();
    assert!(patch.ok);
    assert!(
        std::fs::read_to_string(dir.join("new.txt"))
            .unwrap()
            .contains("alpha")
    );
    assert!(std::fs::read_to_string(&file).unwrap().contains("patched"));

    let viewed = execute_tool(
        &mut repo,
        "str_replace_editor",
        &json!({ "command": "view", "path": "new.txt" }),
        Some(&root),
    )
    .unwrap();
    assert!(viewed.content.contains("alpha"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn read_image_and_job_roundtrip() {
    let dir = std::env::temp_dir().join(format!("wb-agent-img-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    // 1x1 PNG
    let png: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8,
        0xcf, 0xc0, 0x00, 0x00, 0x00, 0x03, 0x00, 0x01, 0x00, 0x05, 0xfe, 0xd4, 0xef, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    std::fs::write(dir.join("dot.png"), png).unwrap();
    let mut repo = MemoryWorkbenchRepository::default();
    let root = dir.to_string_lossy().to_string();
    let img = execute_tool(
        &mut repo,
        "read_image",
        &json!({ "path": "dot.png" }),
        Some(&root),
    )
    .unwrap();
    assert!(img.ok);
    assert!(img.content.contains("png"));
    assert!(
        img.content.contains("未附带文字")
            || img.content.contains("文字：")
            || img.content.contains("OCR 失败")
            || img.content.contains("未做 OCR")
    );

    let job = execute_tool(
        &mut repo,
        "job_start",
        &json!({ "command": "echo hello-job" }),
        Some(&root),
    )
    .unwrap();
    assert!(job.ok);
    let id = job.content.split_whitespace().last().unwrap().to_string();
    for _ in 0..50 {
        if let Some((_, Some(_))) = global_jobs().output(&id) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let out = execute_tool(&mut repo, "job_output", &json!({ "jobId": id }), None).unwrap();
    assert!(out.ok);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn terminal_and_cwd_roundtrip() {
    let dir = std::env::temp_dir().join(format!("wb-agent-term-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut repo = MemoryWorkbenchRepository::default();
    let root = dir.to_string_lossy().to_string();
    let cwd = execute_tool(
        &mut repo,
        "working_directory",
        &json!({ "path": "." }),
        Some(&root),
    )
    .unwrap();
    assert!(cwd.ok);
    let open = execute_tool(
        &mut repo,
        "terminal_open",
        &json!({ "shell": "cmd" }),
        Some(&root),
    )
    .unwrap();
    assert!(open.ok);
    let id = open.content.split_whitespace().last().unwrap().to_string();
    let sent = execute_tool(
        &mut repo,
        "terminal_send",
        &json!({ "terminalId": id, "command": "echo hi-term" }),
        Some(&root),
    )
    .unwrap();
    assert!(sent.ok);
    let listed = execute_tool(&mut repo, "terminal_list", &json!({}), None).unwrap();
    assert!(listed.content.contains(&id));
    let _ = execute_tool(
        &mut repo,
        "terminal_close",
        &json!({ "terminalId": id }),
        None,
    );
    set_agent_cwd(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_add_list_remove() {
    let mut repo = MemoryWorkbenchRepository::default();
    let name = format!("demo-mcp-{}", uuid::Uuid::new_v4());
    let add = execute_tool(
        &mut repo,
        "mcp_add",
        &json!({ "name": name, "command": "npx", "args": ["-y", "demo"] }),
        None,
    )
    .unwrap();
    assert!(add.ok, "{}", add.content);
    let list = execute_tool(&mut repo, "mcp_list", &json!({}), None).unwrap();
    assert!(list.content.contains(&name), "{}", list.content);
    let rm = execute_tool(&mut repo, "mcp_remove", &json!({ "name": name }), None).unwrap();
    assert!(rm.ok, "{}", rm.content);
}

#[test]
fn load_workspace_dependencies_lists_tools() {
    let mut repo = MemoryWorkbenchRepository::default();
    let r = execute_tool(&mut repo, "load_workspace_dependencies", &json!({}), None).unwrap();
    assert!(r.ok);
    assert!(r.content.contains("git:") || r.content.contains("cargo:"));
}
