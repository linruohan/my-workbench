//! PATH 上的 CLI 座位入口。
//!
//! 工作台启动时把本程序复制成 `claude.exe` / `copilot.exe` / `codex.exe` /
//! `opencode.exe` / `pi.exe` 放到 shim 目录，并让守护进程继承这份 PATH。
//! 各 CLI 用自己的 MCP 入口读到同一份 `hadron-forge-mcp`。

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

const SERVER_NAME: &str = "hadron-forge-mcp";
const CODEX_ENV_VARS: &[&str] = &[
    "APPDATA",
    "LOCALAPPDATA",
    "USERPROFILE",
    "HOME",
    "WB_DATA_DIR",
];

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("{err}");
            1
        }
    };
    std::process::exit(code);
}

fn run() -> Result<i32, String> {
    let exe = env::current_exe().map_err(|err| format!("无法定位 shim: {err}"))?;
    let stem = exe
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "shim 文件名无效".to_string())?
        .to_ascii_lowercase();
    let (name, forwarded) = if stem == "wb-cli-shim" {
        let mut args = env::args_os().skip(1);
        let name = args
            .next()
            .and_then(|name| name.into_string().ok())
            .ok_or_else(|| {
                "用法: wb-cli-shim <claude|copilot|codex|opencode|pi> [参数...]".to_string()
            })?;
        (name.to_ascii_lowercase(), args.collect::<Vec<_>>())
    } else {
        (stem, env::args_os().skip(1).collect())
    };
    if !supported(&name) {
        return Err(format!("不支持的 CLI shim: {name}"));
    }
    let shim_dir = exe
        .parent()
        .ok_or_else(|| "shim 目录无效".to_string())?
        .to_path_buf();
    let real = find_real(&name, &shim_dir).ok_or_else(|| format!("找不到真正的 {name}"))?;
    let launch = prepare_launch(&name, forwarded, &shim_dir)?;
    let mut cmd = spawn_command(&real);
    cmd.args(&launch.args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    for (key, value) in &launch.env {
        cmd.env(key, value);
    }
    let status = cmd
        .status()
        .map_err(|err| format!("无法启动 {}: {err}", real.display()))?;
    Ok(status.code().unwrap_or(1))
}

struct Launch {
    args: Vec<OsString>,
    env: Vec<(String, String)>,
}

fn supported(name: &str) -> bool {
    matches!(name, "claude" | "copilot" | "codex" | "opencode" | "pi")
}

fn prepare_launch(name: &str, args: Vec<OsString>, shim_dir: &Path) -> Result<Launch, String> {
    let forge = forge_command(shim_dir)?;
    match name {
        "claude" => Ok(Launch {
            args: rewrite_flag_args(args, "--mcp-config", &shim_dir.join("workbench-mcp.json")),
            env: Vec::new(),
        }),
        "copilot" => Ok(Launch {
            args: rewrite_flag_args(
                args,
                "--additional-mcp-config",
                &shim_dir.join("workbench-mcp.json"),
            ),
            env: Vec::new(),
        }),
        "codex" => Ok(Launch {
            args: rewrite_codex_args(args, &forge),
            env: Vec::new(),
        }),
        "opencode" => Ok(Launch {
            args: rewrite_opencode_args(args),
            env: vec![(
                "OPENCODE_CONFIG_CONTENT".into(),
                opencode_config_content(
                    env::var("OPENCODE_CONFIG_CONTENT").ok().as_deref(),
                    &forge,
                )?,
            )],
        }),
        "pi" => {
            let overlay = prepare_pi_overlay(shim_dir, &forge)?;
            let mut env = vec![(
                "PI_CODING_AGENT_DIR".into(),
                overlay.to_string_lossy().into_owned(),
            )];
            if env::var_os("PI_CODING_AGENT_SESSION_DIR").is_none() {
                env.push((
                    "PI_CODING_AGENT_SESSION_DIR".into(),
                    pi_agent_dir()
                        .join("sessions")
                        .to_string_lossy()
                        .into_owned(),
                ));
            }
            Ok(Launch { args, env })
        }
        _ => Err(format!("不支持的 CLI shim: {name}")),
    }
}

fn forge_command(shim_dir: &Path) -> Result<PathBuf, String> {
    let config = shim_dir.join("workbench-mcp.json");
    let text = fs::read_to_string(&config)
        .map_err(|err| format!("无法读取 {}: {err}", config.display()))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|err| format!("MCP 配置无效: {err}"))?;
    value["mcpServers"][SERVER_NAME]["command"]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| "MCP 配置缺少 hadron-forge-mcp 路径".to_string())
}

#[path = "wb-cli-shim/launch.rs"]
mod launch;
#[path = "wb-cli-shim/pi.rs"]
mod pi;
#[path = "wb-cli-shim/rewrite.rs"]
mod rewrite;

use launch::{find_real, spawn_command};
#[cfg(test)]
use pi::merge_pi_mcp;
use pi::{pi_agent_dir, prepare_pi_overlay};
use rewrite::{
    opencode_config_content, rewrite_codex_args, rewrite_flag_args, rewrite_opencode_args,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_drops_placeholder_mcp_and_appends_real_config() {
        let config = PathBuf::from(r"C:\data\workbench-mcp.json");
        let rewritten = rewrite_flag_args(
            vec![
                OsString::from("--mcp-config"),
                OsString::from("<hadron-forge-mcp>"),
                OsString::from("--model"),
                OsString::from("opus"),
            ],
            "--mcp-config",
            &config,
        );
        let texts: Vec<String> = rewritten
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            texts,
            vec![
                "--model".to_string(),
                "opus".to_string(),
                "--mcp-config".to_string(),
                config.to_string_lossy().into_owned(),
            ]
        );
    }

    #[test]
    fn rewrite_codex_inserts_mcp_overrides_before_double_dash() {
        let forge = PathBuf::from(r"C:\app\hadron-forge-mcp.exe");
        let rewritten = rewrite_codex_args(
            vec![
                OsString::from("exec"),
                OsString::from("--"),
                OsString::from("hello"),
            ],
            &forge,
        );
        let texts: Vec<String> = rewritten
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(texts[0], "exec");
        assert!(texts.windows(2).any(|pair| {
            pair[0] == "-c" && pair[1].contains("mcp_servers.hadron-forge-mcp.command=")
        }));
        assert!(
            texts
                .iter()
                .any(|arg| { arg.contains("default_tools_approval_mode=\"approve\"") })
        );
        assert_eq!(texts[texts.len() - 2], "--");
        assert_eq!(texts[texts.len() - 1], "hello");
    }

    #[test]
    fn opencode_config_uses_v2_servers_and_direct_tools() {
        let forge = PathBuf::from(r"C:\app\hadron-forge-mcp.exe");
        let body = opencode_config_content(None, &forge).unwrap();
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            value["mcp"]["servers"][SERVER_NAME]["command"][0],
            forge.to_string_lossy().as_ref()
        );
        assert_eq!(value["mcp"]["servers"][SERVER_NAME]["codemode"], false);
        let standalone = rewrite_opencode_args(vec![OsString::from("run"), OsString::from("hi")]);
        assert_eq!(standalone[0], "--standalone");
    }

    #[test]
    fn pi_mcp_keeps_existing_servers_and_exposes_workbench_tools() {
        let forge = PathBuf::from(r"C:\app\hadron-forge-mcp.exe");
        let merged = merge_pi_mcp(
            Some(r#"{"mcpServers":{"docs":{"url":"https://example.com/mcp"}}}"#),
            &forge,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(
            value["mcpServers"]["docs"]["url"],
            "https://example.com/mcp"
        );
        assert_eq!(
            value["mcpServers"][SERVER_NAME]["command"],
            forge.to_string_lossy().as_ref()
        );
        assert_eq!(value["mcpServers"][SERVER_NAME]["exposure"], "direct");
    }
}
