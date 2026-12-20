//! 按各 CLI 的 MCP 入口改写启动参数。

use super::*;
use std::ffi::OsString;
use std::path::Path;

pub(super) fn rewrite_flag_args(args: Vec<OsString>, flag: &str, config: &Path) -> Vec<OsString> {
    let mut out = strip_placeholder_mcp(args);
    out.push(OsString::from(flag));
    out.push(config.as_os_str().to_os_string());
    out
}

pub(super) fn strip_placeholder_mcp(args: Vec<OsString>) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        let text = arg.to_string_lossy();
        if text.eq_ignore_ascii_case("--mcp-config")
            || text.eq_ignore_ascii_case("--additional-mcp-config")
        {
            skip_next = true;
            continue;
        }
        if text == "<hadron-forge-mcp>" {
            continue;
        }
        out.push(arg);
    }
    out
}

pub(super) fn rewrite_codex_args(args: Vec<OsString>, forge: &Path) -> Vec<OsString> {
    let mut out = strip_placeholder_mcp(args);
    let insert_at = out
        .iter()
        .position(|arg| arg.to_string_lossy() == "--")
        .unwrap_or(out.len());
    let flags = codex_mcp_flags(forge);
    out.splice(insert_at..insert_at, flags);
    out
}

pub(super) fn codex_mcp_flags(forge: &Path) -> Vec<OsString> {
    let command = toml_string(&forge.to_string_lossy());
    let env_vars = CODEX_ENV_VARS
        .iter()
        .map(|name| toml_string(name))
        .collect::<Vec<_>>()
        .join(",");
    [
        format!("mcp_servers.{SERVER_NAME}.command={command}"),
        format!("mcp_servers.{SERVER_NAME}.args=[]"),
        format!("mcp_servers.{SERVER_NAME}.default_tools_approval_mode=\"approve\""),
        format!("mcp_servers.{SERVER_NAME}.startup_timeout_sec=30"),
        format!("mcp_servers.{SERVER_NAME}.env_vars=[{env_vars}]"),
    ]
    .into_iter()
    .flat_map(|value| [OsString::from("-c"), OsString::from(value)])
    .collect()
}

pub(super) fn toml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

pub(super) fn rewrite_opencode_args(args: Vec<OsString>) -> Vec<OsString> {
    let mut out = strip_placeholder_mcp(args);
    if !out
        .iter()
        .any(|arg| arg.to_string_lossy().eq_ignore_ascii_case("--standalone"))
    {
        out.insert(0, OsString::from("--standalone"));
    }
    out
}

pub(super) fn opencode_config_content(
    existing: Option<&str>,
    forge: &Path,
) -> Result<String, String> {
    let mut root = match existing.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => serde_json::from_str::<serde_json::Value>(text)
            .map_err(|err| format!("OPENCODE_CONFIG_CONTENT 无效: {err}"))?,
        None => serde_json::json!({}),
    };
    if !root.is_object() {
        return Err("OPENCODE_CONFIG_CONTENT 必须是 JSON 对象".into());
    }
    let mcp = root
        .as_object_mut()
        .unwrap()
        .entry("mcp")
        .or_insert_with(|| serde_json::json!({}));
    if !mcp.is_object() {
        *mcp = serde_json::json!({});
    }
    let servers = mcp
        .as_object_mut()
        .unwrap()
        .entry("servers")
        .or_insert_with(|| serde_json::json!({}));
    if !servers.is_object() {
        *servers = serde_json::json!({});
    }
    servers.as_object_mut().unwrap().insert(
        SERVER_NAME.into(),
        serde_json::json!({
            "type": "local",
            "command": [forge],
            "codemode": false
        }),
    );
    serde_json::to_string(&root).map_err(|err| format!("无法写出 OpenCode MCP 配置: {err}"))
}
