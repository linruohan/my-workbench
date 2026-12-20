//! 数据目录迁移。

use super::*;

#[derive(Debug, Clone)]
pub struct MigrateDataReport {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub copied_files: usize,
    pub redirect_written: bool,
}

/// Copy core JSON + rolling `workbench.bak.*` into `dest`, then point the default
/// location at `dest` via `data-redirect.txt` (unless `dest` is the default dir).
/// Does not move/delete the source; does not copy `models/`.
pub fn migrate_data_dir_to(dest: &Path) -> Result<MigrateDataReport> {
    use crate::paths::{
        assert_safe_migrate_dest, clear_data_redirect, default_data_dir, paths_equal,
        write_data_redirect,
    };

    let src = resolve_data_dir()?;
    let default = default_data_dir()?;
    assert_safe_migrate_dest(&src, dest)?;
    fs::create_dir_all(dest).with_context(|| format!("创建目标目录失败: {}", dest.display()))?;

    let mut copied = 0usize;
    for name in backup_core_file_names() {
        let from = src.join(name);
        if from.is_file() {
            fs::copy(&from, dest.join(name))
                .with_context(|| format!("迁移失败: {}", from.display()))?;
            copied += 1;
        }
    }
    // 会话正文分片目录
    for (name, from) in shard_backup_files(&src) {
        let to = dest.join(&name);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("创建迁移子目录失败: {}", parent.display()))?;
        }
        fs::copy(&from, &to).with_context(|| format!("迁移失败: {}", from.display()))?;
        copied += 1;
    }
    // Rolling snapshot backups
    if let Ok(entries) = fs::read_dir(&src) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let is_rolling_backup = BACKUP_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix) && name.ends_with(".json"));
            if is_rolling_backup && path.is_file() {
                fs::copy(&path, dest.join(name))
                    .with_context(|| format!("迁移备份失败: {}", path.display()))?;
                copied += 1;
            }
        }
    }
    if copied == 0 {
        anyhow::bail!("当前数据目录没有可迁移的核心文件");
    }

    let redirect_written = if paths_equal(dest, &default) {
        clear_data_redirect()?;
        false
    } else {
        write_data_redirect(dest)?;
        true
    };

    Ok(MigrateDataReport {
        source: src,
        destination: dest.to_path_buf(),
        copied_files: copied,
        redirect_written,
    })
}

/// Copy data back into the default directory and remove the redirect pointer.
pub fn migrate_data_dir_to_default() -> Result<MigrateDataReport> {
    use crate::paths::default_data_dir;
    let dest = default_data_dir()?;
    migrate_data_dir_to(&dest)
}
