use super::*;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

#[cfg(windows)]
#[test]
fn launcher_uses_sibling_cmd_instead_of_shell_script() {
    let dir = std::env::temp_dir().join(format!("wb-launcher-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("npm");
    let cmd = dir.join("npm.cmd");
    fs::write(&script, "#!/bin/sh\necho no\n").unwrap();
    fs::write(&cmd, "@echo off\r\n").unwrap();
    let resolved = resolve_launcher(&script.display().to_string());
    assert_eq!(resolved, cmd.display().to_string());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn catalog_matches_the_settings_groups() {
    let specs = specs();
    assert_eq!(specs.len(), 30);
    let mut ids = specs.iter().map(|spec| spec.id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 30);
    let count = |category| {
        specs
            .iter()
            .filter(|spec| spec.category == category)
            .count()
    };
    assert_eq!(count(ToolCategory::Runtime), 4);
    assert_eq!(count(ToolCategory::Browser), 3);
    assert_eq!(count(ToolCategory::Docs), 7);
    assert_eq!(count(ToolCategory::Remote), 2);
    assert_eq!(count(ToolCategory::Language), 6);
    assert_eq!(count(ToolCategory::Package), 4);
    assert_eq!(count(ToolCategory::Chart), 4);
    assert!(
        specs
            .iter()
            .any(|spec| spec.id == "node" && !spec.fetchable())
    );
    assert!(
        specs
            .iter()
            .any(|spec| spec.id == "uv" && !spec.fetchable())
    );
    assert!(
        specs
            .iter()
            .any(|spec| spec.id == "matplotlib" && spec.fetchable())
    );
    let catalog = catalog_from_store(&default_store());
    assert!(catalog.rows.iter().all(|row| !row.install_guide.is_empty()));
    assert!(
        catalog
            .row("git")
            .unwrap()
            .install_guide
            .contains("scoop install git")
    );
    assert!(
        catalog
            .row("pp-ocr")
            .unwrap()
            .install_guide
            .contains("PP-OCRv6")
    );
}

#[test]
fn scan_keeps_a_failed_fetch_until_the_tool_appears() {
    let mut tool = StoredTool {
        availability: "failed".into(),
        message: Some("未找到 Scoop".into()),
        ..StoredTool::default()
    };
    apply_hit(&mut tool, Hit::missing());
    assert_eq!(tool.availability, "failed");
    assert_eq!(tool.message.as_deref(), Some("未找到 Scoop"));
    apply_hit(
        &mut tool,
        Hit::installed(std::path::PathBuf::from("git.exe"), None),
    );
    assert_eq!(tool.availability, "installed");
}

#[test]
fn pending_fetch_skips_installed_and_disabled() {
    assert!(needs_fetch(true, true, ToolAvailability::Missing));
    assert!(needs_fetch(true, true, ToolAvailability::Failed));
    assert!(!needs_fetch(true, true, ToolAvailability::Installed));
    assert!(!needs_fetch(true, false, ToolAvailability::Missing));
    assert!(!needs_fetch(false, true, ToolAvailability::Missing));
}

#[test]
fn scheduler_caps_parallelism_and_keeps_a_lane_exclusive() {
    let current = AtomicUsize::new(0);
    let max = AtomicUsize::new(0);
    let python_current = AtomicUsize::new(0);
    let python_max = AtomicUsize::new(0);
    let ran = AtomicUsize::new(0);
    let jobs = vec![
        ("p1".into(), Lane::Python),
        ("p2".into(), Lane::Python),
        ("p3".into(), Lane::Python),
        ("f1".into(), Lane::Free),
        ("f2".into(), Lane::Free),
        ("f3".into(), Lane::Free),
    ];
    schedule_jobs(jobs, &|id| {
        let now = current.fetch_add(1, Ordering::SeqCst) + 1;
        max.fetch_max(now, Ordering::SeqCst);
        let python = id.starts_with('p');
        if python {
            let now = python_current.fetch_add(1, Ordering::SeqCst) + 1;
            python_max.fetch_max(now, Ordering::SeqCst);
        }
        thread::sleep(std::time::Duration::from_millis(40));
        if python {
            python_current.fetch_sub(1, Ordering::SeqCst);
        }
        current.fetch_sub(1, Ordering::SeqCst);
        ran.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(ran.load(Ordering::SeqCst), 6);
    assert!(max.load(Ordering::SeqCst) <= 2);
    assert!(python_max.load(Ordering::SeqCst) <= 1);
    assert!(max.load(Ordering::SeqCst) >= 2);
}

#[test]
fn unavailable_tools_cannot_be_called() {
    assert!(tool_unavailable_reason("Git", true, ToolAvailability::Installed).is_none());
    let closed = tool_unavailable_reason("Git", false, ToolAvailability::Installed).unwrap();
    assert!(closed.contains("已在设置里关闭"));
    let missing = tool_unavailable_reason("PHP", true, ToolAvailability::Missing).unwrap();
    assert!(missing.contains("未安装"));
    let failed = tool_unavailable_reason("PHP", true, ToolAvailability::Failed).unwrap();
    assert!(failed.contains("获取失败"));
}

#[test]
fn shell_segments_name_each_program() {
    assert_eq!(command_program_names("git status"), vec!["git"]);
    assert_eq!(
        command_program_names("echo hi && git status"),
        vec!["echo", "git"]
    );
    assert_eq!(
        command_program_names(r#""C:\Git\cmd\git.exe" status"#),
        vec!["git"]
    );
    assert_eq!(command_program_names("FOO=1 rg -n x"), vec!["rg"]);
    assert_eq!(command_program_names("npm.cmd -v"), vec!["npm"]);
    assert!(catalog_alias("php").is_some());
    assert!(catalog_alias("echo").is_none());
}

#[test]
fn stored_catalog_roundtrip_keeps_enabled_and_status() {
    let dir = std::env::temp_dir().join(format!(
        "wb-tools-{}-{}",
        std::process::id(),
        timestamp().replace([' ', ':'], "-")
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("catalog.json");
    let mut stored = default_store();
    stored.bootstrapped = true;
    stored.scanned_at = Some("2026-11-22 11:00".into());
    stored.tools.get_mut("node").unwrap().enabled = false;
    stored.tools.get_mut("git").unwrap().availability = "installed".into();
    stored.tools.get_mut("git").unwrap().location = Some(r"C:\git.exe".into());
    stored.tools.get_mut("cairo").unwrap().availability = "failed".into();
    stored.tools.get_mut("cairo").unwrap().message = Some("未找到 Scoop".into());
    let text = serde_json::to_string_pretty(&stored).unwrap();
    fs::write(&path, text).unwrap();
    let loaded: StoredCatalog = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let catalog = catalog_from_store(&loaded);
    assert!(catalog.bootstrapped);
    assert!(!catalog.row("node").unwrap().enabled);
    assert_eq!(
        catalog.row("git").unwrap().availability,
        ToolAvailability::Installed
    );
    assert_eq!(
        catalog.row("cairo").unwrap().availability,
        ToolAvailability::Failed
    );
    assert_eq!(catalog.rows.len(), 30);
    let _ = fs::remove_dir_all(&dir);
}
