//! 备份、恢复与数据目录迁移。

use super::*;

pub const BACKUP_MANIFEST_FILE: &str = "manifest.json";
/// Marker written into the data dir by a staged restore; consumed at next start.
pub const RESTORE_MARKER_FILE: &str = "restore-pending.txt";

/// Checksums of one manual backup, so a restore can prove the files survived
/// the trip through disk / cloud sync instead of silently loading a half copy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub version: String,
    pub created_at: i64,
    pub files: Vec<BackupFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFileEntry {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct RestoreReport {
    /// Staged directory under the data dir; applied on the next start.
    pub staged: PathBuf,
    pub files: usize,
    pub created_at: i64,
}

pub(super) fn sha256_file(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read as _;
    let mut file = fs::File::open(path).with_context(|| format!("读取失败: {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Copy the core files into `dest` and write `manifest.json` next to them.
pub(in crate::persist) fn copy_core_with_manifest(src: &Path, dest: &Path) -> Result<usize> {
    fs::create_dir_all(dest).with_context(|| format!("创建备份目录失败: {}", dest.display()))?;
    let mut files = Vec::new();
    for name in backup_core_file_names() {
        let from = src.join(name);
        if !from.is_file() {
            continue;
        }
        fs::copy(&from, dest.join(name))
            .with_context(|| format!("备份失败: {}", from.display()))?;
        files.push(BackupFileEntry {
            name: (*name).to_string(),
            bytes: fs::metadata(&from).map(|m| m.len()).unwrap_or(0),
            sha256: sha256_file(&from)?,
        });
    }
    // 会话正文分片目录：`agent_messages/<thread>.json`，清单里用相对路径记录。
    for (name, from) in shard_backup_files(src) {
        let to = dest.join(&name);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("创建备份子目录失败: {}", parent.display()))?;
        }
        fs::copy(&from, &to).with_context(|| format!("备份失败: {}", from.display()))?;
        files.push(BackupFileEntry {
            name,
            bytes: fs::metadata(&from).map(|m| m.len()).unwrap_or(0),
            sha256: sha256_file(&from)?,
        });
    }
    if files.is_empty() {
        anyhow::bail!("数据目录中没有可备份的核心文件");
    }
    let copied = files.len();
    let manifest = BackupManifest {
        version: env!("CARGO_PKG_VERSION").to_string(),
        created_at: wb_domain::now_ms(),
        files,
    };
    let json = serde_json::to_string_pretty(&manifest).context("序列化备份清单失败")?;
    write_text_atomic(&dest.join(BACKUP_MANIFEST_FILE), &json)?;
    Ok(copied)
}

/// Files included in a manual one-click backup (excludes large model caches).
pub fn backup_core_file_names() -> &'static [&'static str] {
    &[
        STORE_FILE,
        AGENT_MESSAGES_FILE,
        PREFS_FILE,
        THEME_FILE,
        CREDENTIALS_FILE,
        PROVIDERS_FILE,
    ]
}

/// Transcript shard files under `src/agent_messages/`, as `(manifest name, path)`.
pub(super) fn shard_backup_files(src: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(src.join(AGENT_MESSAGES_DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("json")
        })
        .filter_map(|path| {
            let file_name = path.file_name()?.to_str()?.to_string();
            Some((format!("{AGENT_MESSAGES_DIR}/{file_name}"), path))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// 清单条目是否属于允许恢复的范围（顶层核心文件或分片目录下的 json）。
pub(super) fn is_backup_entry_name(name: &str) -> bool {
    backup_core_file_names().contains(&name)
        || (name.starts_with("agent_messages/")
            && name.ends_with(".json")
            && !name.contains("..")
            && !name.contains('\\'))
}

/// Copy core JSON files into `<data>/exports/my-workbench-backup-<stamp>/`.
/// Returns the destination directory.
pub fn backup_core_data() -> Result<PathBuf> {
    let src = ensure_data_dir()?;
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let dest = src
        .join(EXPORTS_DIR)
        .join(format!("my-workbench-backup-{stamp}"));
    copy_core_with_manifest(&src, &dest)?;
    Ok(dest)
}

/// Copy core JSON files into `dest_parent/my-workbench-backup-<stamp>/`.
pub fn backup_core_data_to(dest_parent: &Path) -> Result<PathBuf> {
    let src = ensure_data_dir()?;
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let dest = dest_parent.join(format!("my-workbench-backup-{stamp}"));
    copy_core_with_manifest(&src, &dest)?;
    Ok(dest)
}

/// Once per day, copy `src` to `<prefix><day>.json` next to it.
pub(in crate::persist) fn maybe_daily_backup(src: &Path, prefix: &str) -> Result<()> {
    if !src.exists() {
        return Ok(());
    }
    let dir = src.parent().unwrap_or_else(|| Path::new("."));
    let stamp = wb_domain::format_local_day(wb_domain::now_ms());
    let backup = dir.join(format!("{prefix}{stamp}.json"));
    if backup.exists() {
        return Ok(());
    }
    fs::copy(src, &backup)?;
    prune_backups(dir)?;
    Ok(())
}

pub(in crate::persist) fn list_backups_for(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut backups: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(prefix) && n.ends_with(".json"))
                .unwrap_or(false)
        })
        .collect();
    backups.sort();
    backups
}

/// Main snapshot backups, oldest first.
pub(in crate::persist) fn list_backups(dir: &Path) -> Vec<PathBuf> {
    list_backups_for(dir, MAIN_BACKUP_PREFIX)
}

pub(in crate::persist) fn prune_backups(dir: &Path) -> Result<()> {
    for prefix in BACKUP_PREFIXES {
        let mut backups = list_backups_for(dir, prefix);
        while backups.len() > MAX_ROLLING_BACKUPS {
            if let Some(old) = backups.first().cloned() {
                let _ = fs::remove_file(&old);
                backups.remove(0);
            } else {
                break;
            }
        }
    }
    Ok(())
}

mod migrate;
mod restore;

pub use migrate::*;
pub(in crate::persist) use restore::apply_pending_restore;
pub use restore::stage_restore_from;
#[cfg(test)]
pub(in crate::persist) use restore::stage_restore_into;
