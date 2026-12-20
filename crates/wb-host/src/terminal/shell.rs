//! 终端 shell 解析与交互启动参数。

use crate::shell::which_bin;
use portable_pty::CommandBuilder;
use std::path::PathBuf;

/// Git for Windows `bash.exe`. `System32\bash.exe` is the WSL launcher and
/// exits or hangs inside ConPTY, so it is never used.
pub(super) fn git_bash_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(root) = std::env::var_os(key) {
            candidates.push(PathBuf::from(root).join("Git").join("bin").join("bash.exe"));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Programs")
                .join("Git")
                .join("bin")
                .join("bash.exe"),
        );
    }
    candidates.push(PathBuf::from(r"C:\Program Files\Git\bin\bash.exe"));
    candidates.into_iter().find(|path| path.is_file())
}

pub(super) fn default_shell() -> String {
    #[cfg(windows)]
    {
        if git_bash_exe().is_some() {
            "bash".into()
        } else if which_bin("pwsh").is_some() {
            "pwsh".into()
        } else {
            "powershell".into()
        }
    }
    #[cfg(not(windows))]
    {
        "bash".into()
    }
}

pub(super) fn resolve_terminal_shell(shell: &str) -> String {
    match shell.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => default_shell(),
        "psh" | "powershell" | "powershell.exe" => "powershell".into(),
        "cmd" | "cmd.exe" => "cmd".into(),
        "pwsh" | "pwsh.exe" => "pwsh".into(),
        "bash" | "sh" => "bash".into(),
        "alacritty" => "alacritty".into(),
        _ => shell.trim().to_string(),
    }
}

pub(super) fn interactive_shell(shell: &str) -> CommandBuilder {
    let s = shell.to_ascii_lowercase();
    if s.contains("bash") || s == "sh" {
        // Full path to Git Bash. A bare `bash` on Windows often resolves to
        // the WSL stub. `--login -i` is what keeps the MSYS session alive in ConPTY.
        let bin = git_bash_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "bash".into());
        let mut cmd = CommandBuilder::new(bin);
        cmd.arg("--login");
        cmd.arg("-i");
        cmd
    } else if s == "cmd" || s == "cmd.exe" {
        CommandBuilder::new(if cfg!(windows) { "cmd.exe" } else { "sh" })
    } else if s == "pwsh" || s.contains("pwsh") {
        let mut cmd = CommandBuilder::new("pwsh");
        cmd.arg("-NoLogo");
        cmd
    } else if s.contains("powershell") {
        let mut cmd = CommandBuilder::new("powershell");
        cmd.arg("-NoLogo");
        cmd.arg("-NoProfile");
        cmd
    } else {
        let bin = if which_bin("pwsh").is_some() {
            "pwsh"
        } else if cfg!(windows) {
            "powershell"
        } else {
            "bash"
        };
        let mut cmd = CommandBuilder::new(bin);
        if bin != "bash" {
            cmd.arg("-NoLogo");
            cmd.arg("-NoProfile");
        } else {
            cmd.arg("-i");
        }
        cmd
    }
}
