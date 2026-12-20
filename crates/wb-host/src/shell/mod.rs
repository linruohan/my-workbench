use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn run_shell_in(
    command: &str,
    cwd: Option<&str>,
    workspace_root: Option<&str>,
    timeout_secs: u64,
) -> Result<ShellResult> {
    #[cfg(windows)]
    {
        run_shell_kind("cmd", command, cwd, workspace_root, timeout_secs)
    }
    #[cfg(not(windows))]
    {
        run_shell_kind("bash", command, cwd, workspace_root, timeout_secs)
    }
}

/// Run with an explicit shell kind: `bash` / `pwsh` / `cmd`.
pub fn run_shell_kind(
    kind: &str,
    command: &str,
    cwd: Option<&str>,
    workspace_root: Option<&str>,
    timeout_secs: u64,
) -> Result<ShellResult> {
    let mut cmd = match kind.to_lowercase().as_str() {
        "bash" | "sh" => {
            let mut c = Command::new("bash");
            c.args(["-lc", command]);
            c
        }
        "pwsh" | "powershell" => {
            let mut c = Command::new("pwsh");
            c.args(["-NoProfile", "-NonInteractive", "-Command", command]);
            c
        }
        _ => {
            #[cfg(windows)]
            {
                let mut c = Command::new("cmd");
                c.args(["/C", command]);
                c
            }
            #[cfg(not(windows))]
            {
                let mut c = Command::new("sh");
                c.args(["-lc", command]);
                c
            }
        }
    };
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    apply_agent_shell_env(&mut cmd, workspace_root.or(cwd), cwd);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().context("启动 shell 失败")?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let err_buf = Arc::new(Mutex::new(Vec::new()));
    if let Some(mut out) = stdout {
        let buf = out_buf.clone();
        thread::spawn(move || {
            let mut local = Vec::new();
            let _ = out.read_to_end(&mut local);
            *buf.lock().unwrap() = local;
        });
    }
    if let Some(mut err) = stderr {
        let buf = err_buf.clone();
        thread::spawn(move || {
            let mut local = Vec::new();
            let _ = err.read_to_end(&mut local);
            *buf.lock().unwrap() = local;
        });
    }
    let started = std::time::Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) => {
                thread::sleep(Duration::from_millis(20));
                let stdout = String::from_utf8_lossy(&out_buf.lock().unwrap()).to_string();
                let stderr = String::from_utf8_lossy(&err_buf.lock().unwrap()).to_string();
                return Ok(ShellResult {
                    code: status.code().unwrap_or(-1),
                    stdout,
                    stderr,
                });
            }
            None if started.elapsed() > Duration::from_secs(timeout_secs) => {
                // cmd /C 拉起的子进程不会随父进程退出，只 kill 父进程会留下
                // 孤儿进程继续跑（还可能占着文件）。走进程树硬杀。
                kill_pid(child.id());
                let _ = child.wait();
                anyhow::bail!("命令超时（{timeout_secs}s）");
            }
            None => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Scrub inherited secrets / host `WB_*`, then inject managed agent facts.
pub fn apply_agent_shell_env(cmd: &mut Command, workspace_root: Option<&str>, cwd: Option<&str>) {
    cmd.env_clear();
    for (key, value) in scrubbed_agent_env(workspace_root, cwd) {
        cmd.env(key, value);
    }
}

/// Allowlisted environment for agent shells and PTY sessions.
pub fn scrubbed_agent_env(
    workspace_root: Option<&str>,
    cwd: Option<&str>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (key, value) in std::env::vars() {
        if is_allowed_env_key(&key) {
            out.push((key, value));
        }
    }
    out.push(("WB_AGENT_SHELL".into(), "1".into()));
    if let Some(home) = dirs::home_dir() {
        out.push(("WB_HOME".into(), home.display().to_string()));
    }
    if let Some(root) = workspace_root.filter(|s| !s.is_empty()) {
        out.push(("WB_WORKSPACE_ROOT".into(), root.to_string()));
    }
    if let Some(cwd) = cwd.filter(|s| !s.is_empty()) {
        out.push(("WB_CWD".into(), cwd.to_string()));
    } else if let Some(root) = workspace_root.filter(|s| !s.is_empty()) {
        out.push(("WB_CWD".into(), root.to_string()));
    }
    out.push(("TERM".into(), "xterm-256color".into()));
    out
}

fn is_allowed_env_key(key: &str) -> bool {
    if key.starts_with("WB_") {
        return false;
    }
    let upper = key.to_ascii_uppercase();
    if upper.contains("SECRET")
        || upper.contains("PASSWORD")
        || upper.contains("TOKEN")
        || upper.contains("API_KEY")
        || upper.contains("ACCESS_KEY")
    {
        return false;
    }
    const ALLOW: &[&str] = &[
        "PATH",
        "PATHEXT",
        "SystemRoot",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "HOME",
        "USERPROFILE",
        "USERNAME",
        "USER",
        "TEMP",
        "TMP",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "TERM",
        "COLORTERM",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "OS",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "PSModulePath",
        "PROMPT",
        "SHELL",
        "SHLVL",
    ];
    ALLOW.iter().any(|k| k.eq_ignore_ascii_case(key))
}

/// Probe common workspace toolchain binaries on PATH.
pub fn probe_workspace_dependencies() -> Vec<(String, Option<String>)> {
    const NAMES: &[&str] = &[
        "node", "npm", "pnpm", "yarn", "python", "python3", "pip", "cargo", "rustc", "git", "rg",
    ];
    NAMES
        .iter()
        .map(|name| ((*name).to_string(), which_bin(name)))
        .collect()
}

mod jobs;
mod which;

use jobs::kill_pid;

pub use jobs::*;
pub use which::*;

#[cfg(test)]
mod env_tests {
    use super::which::pick_windows_command;
    use super::*;

    #[test]
    fn allowlist_keeps_path_drops_secrets_and_wb() {
        assert!(is_allowed_env_key("PATH"));
        assert!(is_allowed_env_key("Path"));
        assert!(!is_allowed_env_key("WB_HOME"));
        assert!(!is_allowed_env_key("OPENAI_API_KEY"));
        assert!(!is_allowed_env_key("MY_SECRET"));
    }

    #[test]
    fn windows_command_prefers_cmd_over_shell_script() {
        let picked = pick_windows_command(vec![
            r"C:\software\nodejs\npm".into(),
            r"C:\software\nodejs\npm.cmd".into(),
        ]);
        assert_eq!(picked.as_deref(), Some(r"C:\software\nodejs\npm.cmd"));
        let scooped = pick_windows_command(vec![
            r"C:\software\scoop\shims\scoop".into(),
            r"C:\software\scoop\shims\scoop.cmd".into(),
        ]);
        assert_eq!(
            scooped.as_deref(),
            Some(r"C:\software\scoop\shims\scoop.cmd")
        );
        let exe = pick_windows_command(vec![
            r"C:\software\git\cmd\git.exe".into(),
            r"C:\software\git\cmd\git.cmd".into(),
        ]);
        assert_eq!(exe.as_deref(), Some(r"C:\software\git\cmd\git.exe"));
    }
}
