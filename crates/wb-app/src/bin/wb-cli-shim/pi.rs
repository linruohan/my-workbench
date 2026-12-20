//! Pi CLI 的 MCP 覆盖目录。

use super::SERVER_NAME;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn pi_agent_dir() -> PathBuf {
    if let Some(dir) = env::var_os("PI_CODING_AGENT_DIR") {
        return PathBuf::from(dir);
    }
    home_dir().join(".pi").join("agent")
}

pub(super) fn home_dir() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(super) fn prepare_pi_overlay(shim_dir: &Path, forge: &Path) -> Result<PathBuf, String> {
    let real = pi_agent_dir();
    let overlay = shim_dir.join("pi-agent");
    fs::create_dir_all(&overlay).map_err(|err| format!("无法创建 Pi 配置目录: {err}"))?;
    if real.is_dir() {
        mirror_pi_agent_dir(&real, &overlay)?;
    }
    let existing = fs::read_to_string(real.join("mcp.json")).ok();
    let merged = merge_pi_mcp(existing.as_deref(), forge)?;
    fs::write(overlay.join("mcp.json"), merged)
        .map_err(|err| format!("无法写入 Pi MCP 配置: {err}"))?;
    Ok(overlay)
}

pub(super) fn mirror_pi_agent_dir(real: &Path, overlay: &Path) -> Result<(), String> {
    let entries = fs::read_dir(real).map_err(|err| format!("无法读取 Pi 配置目录: {err}"))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("无法读取 Pi 配置目录: {err}"))?;
        let name = entry.file_name();
        if name == "mcp.json" || name == "sessions" {
            continue;
        }
        let dest = overlay.join(&name);
        let src = entry.path();
        if src.is_dir() {
            copy_dir(&src, &dest)?;
        } else {
            link_or_copy(&src, &dest)?;
        }
    }
    Ok(())
}

pub(super) fn copy_dir(src: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|err| format!("无法复制 {}: {err}", src.display()))?;
    let entries = fs::read_dir(src).map_err(|err| format!("无法读取 {}: {err}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("无法读取 {}: {err}", src.display()))?;
        let target = dest.join(entry.file_name());
        let path = entry.path();
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            link_or_copy(&path, &target)?;
        }
    }
    Ok(())
}

pub(super) fn link_or_copy(src: &Path, dest: &Path) -> Result<(), String> {
    let _ = fs::remove_file(dest);
    if fs::hard_link(src, dest).is_ok() {
        return Ok(());
    }
    fs::copy(src, dest)
        .map(|_| ())
        .map_err(|err| format!("无法同步 {}: {err}", src.display()))
}

pub(super) fn merge_pi_mcp(existing: Option<&str>, forge: &Path) -> Result<String, String> {
    let mut root = match existing.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => serde_json::from_str::<serde_json::Value>(text)
            .map_err(|err| format!("Pi mcp.json 无效: {err}"))?,
        None => serde_json::json!({}),
    };
    if !root.is_object() {
        root = serde_json::json!({});
    }
    let servers = root
        .as_object_mut()
        .unwrap()
        .entry("mcpServers")
        .or_insert_with(|| serde_json::json!({}));
    if !servers.is_object() {
        *servers = serde_json::json!({});
    }
    servers.as_object_mut().unwrap().insert(
        SERVER_NAME.into(),
        serde_json::json!({
            "command": forge,
            "args": [],
            "exposure": "direct"
        }),
    );
    serde_json::to_string_pretty(&root).map_err(|err| format!("无法写出 Pi MCP 配置: {err}"))
}
