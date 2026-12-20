//! 探测命令执行与版本解析。

use crate::shell::which_bin;
use std::path::Path;
use std::process::{Command, Stdio};

pub(in crate::tools) fn version_of(path: &Path, args: &[&str]) -> Option<String> {
    if args.is_empty() {
        return None;
    }
    let args = args
        .iter()
        .map(|arg| (*arg).to_string())
        .collect::<Vec<_>>();
    let out = run_program_path(path, &args).ok()?;
    first_line(&out.stdout).or_else(|| first_line(&out.stderr))
}

pub(in crate::tools) fn parse_major(version: &str) -> Option<u32> {
    version
        .trim()
        .trim_start_matches('v')
        .split(['.', ' ', '-'])
        .next()?
        .parse()
        .ok()
}

pub(in crate::tools) struct CmdOut {
    pub(in crate::tools) code: i32,
    pub(in crate::tools) stdout: String,
    pub(in crate::tools) stderr: String,
}

pub(in crate::tools) fn run_program(program: &str, args: &[String]) -> Result<CmdOut, String> {
    let resolved = which_bin(program).unwrap_or_else(|| program.to_string());
    run_resolved(&resolved, args, program)
}

pub(in crate::tools) fn run_program_path(path: &Path, args: &[String]) -> Result<CmdOut, String> {
    let label = path.display().to_string();
    run_resolved(&label, args, &label)
}

/// Extensionless `scoop` and `npm` shims are shell scripts. Run the sibling `.cmd` or `.exe`.
pub(in crate::tools) fn resolve_launcher(resolved: &str) -> String {
    let lower = resolved.to_ascii_lowercase();
    if lower.ends_with(".exe")
        || lower.ends_with(".cmd")
        || lower.ends_with(".bat")
        || lower.ends_with(".com")
    {
        return resolved.to_string();
    }
    #[cfg(windows)]
    {
        let path = Path::new(resolved);
        for ext in ["exe", "cmd", "bat", "com"] {
            let candidate = path.with_extension(ext);
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    resolved.to_string()
}

pub(in crate::tools) fn run_resolved(
    resolved: &str,
    args: &[String],
    label: &str,
) -> Result<CmdOut, String> {
    let resolved = resolve_launcher(resolved);
    let mut cmd = Command::new(&resolved);
    cmd.args(args);
    hide_console(&mut cmd);
    cmd.stdin(Stdio::null());
    cmd.env("CI", "1");
    match cmd.output() {
        Ok(out) => Ok(CmdOut {
            code: out.status.code().unwrap_or(1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }),
        Err(err) => Err(format!("无法运行 {label}：{err}")),
    }
}

#[cfg(windows)]
pub(in crate::tools) fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
pub(in crate::tools) fn hide_console(_cmd: &mut Command) {}

pub(in crate::tools) fn command_error(program: &str, out: &CmdOut) -> String {
    let detail = last_line(&out.stderr)
        .or_else(|| last_line(&out.stdout))
        .unwrap_or_else(|| "没有输出".into());
    format!("{program} 退出码 {}：{detail}", out.code)
}

pub(in crate::tools) fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(120).collect())
}

pub(in crate::tools) fn last_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(|line| line.chars().take(240).collect())
}
