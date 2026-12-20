//! 查找并启动真实 CLI。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn spawn_command(real: &Path) -> Command {
    if is_batch(real) {
        let mut cmd = Command::new("cmd.exe");
        cmd.arg("/D").arg("/C").arg(real);
        cmd
    } else {
        Command::new(real)
    }
}

pub(super) fn is_batch(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

pub(super) fn find_real(name: &str, shim_dir: &Path) -> Option<PathBuf> {
    if let Some(mapped) = mapped_real(name, shim_dir) {
        return Some(mapped);
    }
    let path = env::var_os("PATH")?;
    let exts = executable_exts();
    for dir in env::split_paths(&path) {
        if same_dir(&dir, shim_dir) {
            continue;
        }
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub(super) fn mapped_real(name: &str, shim_dir: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(shim_dir.join("real-paths.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let path = PathBuf::from(value.get(name)?.as_str()?);
    path.is_file().then_some(path)
}

pub(super) fn executable_exts() -> Vec<String> {
    let mut exts = Vec::new();
    if cfg!(windows) {
        if let Some(pathext) = env::var_os("PATHEXT") {
            for ext in env::split_paths(&pathext) {
                let text = ext.to_string_lossy().to_string();
                if !text.is_empty() {
                    exts.push(text);
                }
            }
        }
        if exts.is_empty() {
            exts.extend([".COM", ".EXE", ".BAT", ".CMD"].map(str::to_string));
        }
        exts.push(String::new());
    } else {
        exts.push(String::new());
    }
    exts
}

pub(super) fn same_dir(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}
