//! 给会读 MCP 配置的 CLI 座位补上工作台工具。
//!
//! 当前 gluon 把 Claude 的 `--mcp-config` 留成字面量 `<hadron-forge-mcp>`，
//! Codex / OpenCode / Pi 的 CLI 座位也没有内置 MCP 注入。启动时把 shim 目录
//! 放到 PATH 前面，由 shim 按各 CLI 自己的配置入口补上 `hadron-forge-mcp`。
//! 座位若把 CLI 写成绝对路径或 `claude.cmd`，gluon 会绕过 PATH；启动时把这类
//! 程序名收成裸名，并把原来的目录记进 `real-paths.json`。

#![allow(dead_code)]

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SHIM_DIR_NAME: &str = "cli-shims";
const SHIM_NAMES: &[&str] = &["claude", "copilot", "codex", "opencode", "pi"];
const REAL_PATHS_FILE: &str = "real-paths.json";
const WORKSPACES_FILE: &str = "workspaces.json";

/// 安装 CLI shim，并把该目录放到本进程 PATH 最前。守护进程会继承这份 PATH。
pub fn install() {
    let Ok(dir) = shim_dir() else {
        return;
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        log::warn!("无法创建 CLI shim 目录: {err}");
        return;
    }
    if let Err(err) = write_mcp_config(&dir) {
        log::warn!("无法写入工作台 MCP 配置: {err}");
        return;
    }
    if let Err(err) = install_shim_binaries(&dir) {
        log::warn!("无法安装 CLI shim: {err}");
    }
    prepend_path(&dir);
    adopt_known_workspaces();
}

/// 把已知工作区和全局目录里的绝对路径 CLI 收成裸名，让后续 gluon 走 PATH shim。
pub fn adopt_known_workspaces() {
    if let Some(catalogue) = adopt::catalogue_team_path() {
        adopt::adopt_team_file(&catalogue);
    }
    if let Ok(path) = wb_store::data_file_path(WORKSPACES_FILE) {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                if let Some(roots) = value.get("roots").and_then(Value::as_array) {
                    for root in roots.iter().filter_map(Value::as_str) {
                        adopt::adopt_team_file(
                            &PathBuf::from(root).join(".hadron").join("team.json"),
                        );
                    }
                }
            }
        }
    }
    prepend_recorded_dirs();
}

/// 守护进程启动前改写本会话会读到的 team 文件，并在后台跟着 Providers 保存再改一次。
pub fn adopt_field_cli_programs(field: &Path) {
    adopt::adopt_team_file(&adopt::repo_team_path(field));
    if let Some(catalogue) = adopt::catalogue_team_path() {
        adopt::adopt_team_file(&catalogue);
    }
    prepend_recorded_dirs();
}

pub fn watch_field_cli_programs(field: PathBuf) {
    std::thread::Builder::new()
        .name("wb-cli-abs".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(400));
                adopt_field_cli_programs(&field);
            }
        })
        .ok();
}

pub(super) fn shim_dir() -> anyhow::Result<PathBuf> {
    Ok(wb_store::ensure_data_dir()?.join(SHIM_DIR_NAME))
}

fn sibling_exe(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.parent()
                .map(|dir| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        })
        .unwrap_or_else(|| PathBuf::from(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
}

fn write_mcp_config(dir: &Path) -> anyhow::Result<()> {
    let exe = sibling_exe("hadron-forge-mcp");
    let body = serde_json::json!({
        "mcpServers": {
            "hadron-forge-mcp": {
                "command": exe,
                "args": []
            }
        }
    });
    std::fs::write(
        dir.join("workbench-mcp.json"),
        serde_json::to_vec_pretty(&body)?,
    )?;
    Ok(())
}

fn install_shim_binaries(dir: &Path) -> anyhow::Result<()> {
    let source = sibling_exe("wb-cli-shim");
    if !source.is_file() {
        anyhow::bail!("找不到 {}", source.display());
    }
    for name in SHIM_NAMES {
        let dest = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(&source, &dest)?;
    }
    Ok(())
}

pub(super) fn prepend_path(dir: &Path) {
    let current = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![dir.to_path_buf()];
    paths.extend(std::env::split_paths(&current).filter(|path| path != dir));
    set_path(paths);
}

pub(super) fn prepend_recorded_dirs() {
    let Ok(dir) = shim_dir() else {
        return;
    };
    let recorded = adopt::read_real_paths(&dir);
    if recorded.is_empty() {
        return;
    }
    let current = std::env::var_os("PATH").unwrap_or_default();
    let mut paths: Vec<PathBuf> = std::env::split_paths(&current).collect();
    let insert_at = paths
        .iter()
        .position(|path| path == &dir)
        .map(|index| index + 1)
        .unwrap_or(0);
    for real in recorded.values() {
        if let Some(parent) = real.parent() {
            if parent.as_os_str().is_empty() {
                continue;
            }
            if !paths.iter().any(|path| path == parent) {
                paths.insert(insert_at, parent.to_path_buf());
            }
        }
    }
    set_path(paths);
}

fn set_path(paths: Vec<PathBuf>) {
    if let Ok(joined) = std::env::join_paths(paths) {
        // SAFETY: 启动阶段或守护进程自己的监视线程改 PATH；gluon 拉 CLI 时读到的是新值。
        unsafe { std::env::set_var("PATH", joined) };
    }
}

pub(super) mod adopt;
#[cfg(test)]
mod tests;
