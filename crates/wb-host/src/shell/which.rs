//! PATH 查找与 Windows 命令挑选。

use serde::{Deserialize, Serialize};
use std::process::{Command, Stdio};

pub(super) type WhichCache = std::sync::Mutex<std::collections::HashMap<String, Option<String>>>;

pub(super) fn which_bin_cache() -> &'static WhichCache {
    static CACHE: std::sync::OnceLock<WhichCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn which_bin(name: &str) -> Option<String> {
    // Each probe spawns `where`/`which`, which costs ~70 ms on Windows. Status
    // checks call this several times per refresh, so results are memoised.
    if let Ok(cache) = which_bin_cache().lock()
        && let Some(hit) = cache.get(name)
    {
        return hit.clone();
    }
    let found = which_bin_uncached(name);
    if let Ok(mut cache) = which_bin_cache().lock() {
        cache.insert(name.to_string(), found.clone());
    }
    found
}

pub(super) fn which_bin_uncached(name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = Command::new("where")
            .arg(name)
            .creation_flags(0x0800_0000)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let lines = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        pick_windows_command(lines)
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("which")
            .arg(name)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}

/// Drop memoised lookups, so a tool installed after startup is found again.
pub fn which_bin_cache_clear() {
    if let Ok(mut cache) = which_bin_cache().lock() {
        cache.clear();
    }
}

/// `where` lists extensionless shell scripts ahead of `npm.cmd` / `scoop.cmd`.
/// Those scripts are not Win32 images and fail with os error 193.
pub(crate) fn pick_windows_command(candidates: Vec<String>) -> Option<String> {
    fn rank(path: &str) -> u8 {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".exe") {
            0
        } else if lower.ends_with(".cmd") || lower.ends_with(".bat") || lower.ends_with(".com") {
            1
        } else {
            2
        }
    }
    candidates
        .iter()
        .filter(|path| rank(path) < 2)
        .min_by_key(|path| rank(path))
        .cloned()
        .or_else(|| candidates.into_iter().next())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub id: String,
    pub command: String,
    pub done: bool,
    pub code: Option<i32>,
}
