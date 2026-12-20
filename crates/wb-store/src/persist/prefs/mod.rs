//! 偏好设置读写与损坏隔离。

use super::*;

mod peer;
mod theme;

pub use peer::*;

#[cfg(test)]
pub(in crate::persist) use peer::{
    PREFS_PEER_APPLIED_PREFIX, PREFS_PEER_BAD_PREFIX, PREFS_PEER_CONFLICT_PREFIX,
};
#[cfg(test)]
pub(in crate::persist) use theme::{ThemeFile, parse_theme_mode};

use theme::{load_theme_file_mode, save_theme_file};

pub fn load_prefs() -> Result<AppPrefs> {
    let _guard = prefs_lock().lock().unwrap_or_else(|e| e.into_inner());
    load_prefs_unlocked()
}

pub fn save_prefs(prefs: &AppPrefs) -> Result<()> {
    let _guard = prefs_lock().lock().unwrap_or_else(|e| e.into_inner());
    save_prefs_unlocked(prefs)
}

/// Read-modify-write under the prefs lock so concurrent tools/tests don't clobber each other.
pub fn update_prefs<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&mut AppPrefs) -> Result<T>,
{
    let _guard = prefs_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut prefs = load_prefs_unlocked()?;
    let out = f(&mut prefs)?;
    save_prefs_unlocked(&prefs)?;
    Ok(out)
}

fn load_prefs_unlocked() -> Result<AppPrefs> {
    let path = prefs_path()?;
    let prefs_existed = path.is_file();
    let mut prefs = if !prefs_existed {
        AppPrefs::default()
    } else {
        let text = fs::read_to_string(&path)?;
        if text.trim().is_empty() {
            AppPrefs::default()
        } else {
            match serde_json::from_str::<AppPrefs>(&text) {
                Ok(prefs) => prefs,
                Err(err) => {
                    // 解析失败时不能直接回默认值：下一次保存就会把工作区路径、
                    // 主题、最近笔记一起覆盖掉。先留档再看能不能救回来。
                    let quarantined = quarantine_prefs(&path);
                    log::warn!(
                        "prefs.json 解析失败（{err}），{}",
                        quarantined
                            .map(|p| format!("已另存为 {}", p.display()))
                            .unwrap_or_else(|e| format!("另存失败：{e}"))
                    );
                    AppPrefs::default()
                }
            }
        }
    };
    // 仅在尚无 prefs.json 时用 theme.json 补齐（兼容旧 Tauri 数据）
    if !prefs_existed && let Some(mode) = load_theme_file_mode() {
        prefs.theme_mode = mode;
    }
    Ok(prefs)
}

/// Move a corrupt `prefs.json` aside so the next save writes a clean file
/// instead of trampling the (possibly recoverable) original.
fn quarantine_prefs(path: &Path) -> Result<PathBuf> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let mut dest = dir.join(format!("prefs.corrupt-{stamp}.json"));
    let mut n = 1usize;
    while dest.exists() {
        dest = dir.join(format!("prefs.corrupt-{stamp}-{n}.json"));
        n += 1;
    }
    fs::rename(path, &dest)
        .with_context(|| format!("隔离损坏的 prefs.json 失败: {}", path.display()))?;
    prune_corrupt_with_prefix(dir, "prefs.corrupt-", 5);
    Ok(dest)
}

fn save_prefs_unlocked(prefs: &AppPrefs) -> Result<()> {
    let path = prefs_path()?;
    let json = serde_json::to_string_pretty(prefs)?;
    write_text_atomic(&path, &json)?;
    let _ = save_theme_file(prefs.theme_mode);
    Ok(())
}

/// 与 [`save_prefs_unlocked`] 相同的序列化写入，但写到显式目录（peer 合并 / 测试用）；
/// 不写 theme 镜像，需要时由调用方补。
pub(in crate::persist) fn save_prefs_into(dir: &Path, prefs: &AppPrefs) -> Result<()> {
    let path = dir.join(PREFS_FILE);
    let json = serde_json::to_string_pretty(prefs)?;
    write_text_atomic(&path, &json)
}
