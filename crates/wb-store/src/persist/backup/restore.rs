//! 校验备份并暂存，下次启动再落地。

use super::*;

/// Verify a manual backup (manifest + sha256) and stage it under the data dir.
///
/// The files are *not* swapped in immediately: the running app still holds the
/// old repository in memory and would write it back on exit. `load_store` picks
/// the staged copy up on the next start, after moving the current files aside.
pub fn stage_restore_from(backup_dir: &Path) -> Result<RestoreReport> {
    let data = ensure_data_dir()?;
    stage_restore_into(&data, backup_dir)
}

pub(in crate::persist) fn stage_restore_into(
    data: &Path,
    backup_dir: &Path,
) -> Result<RestoreReport> {
    let manifest_path = backup_dir.join(BACKUP_MANIFEST_FILE);
    let text = fs::read_to_string(&manifest_path).with_context(|| {
        format!(
            "这不是本应用的备份（缺少 {}）: {}",
            BACKUP_MANIFEST_FILE,
            backup_dir.display()
        )
    })?;
    let manifest: BackupManifest = serde_json::from_str(&text).context("备份清单解析失败")?;
    if manifest.files.is_empty() {
        anyhow::bail!("备份清单为空，拒绝恢复");
    }
    for entry in &manifest.files {
        if !is_backup_entry_name(&entry.name) {
            continue;
        }
        let path = backup_dir.join(&entry.name);
        let meta = fs::metadata(&path).with_context(|| format!("备份缺少 {}", entry.name))?;
        if meta.len() != entry.bytes {
            anyhow::bail!("备份文件 {} 大小不符，可能已损坏", entry.name);
        }
        let actual = sha256_file(&path)?;
        if !actual.eq_ignore_ascii_case(&entry.sha256) {
            anyhow::bail!("备份文件 {} 校验失败，可能已损坏", entry.name);
        }
    }
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let mut staged = data.join(format!("restore-{stamp}"));
    let mut n = 1usize;
    while staged.exists() {
        staged = data.join(format!("restore-{stamp}-{n}"));
        n += 1;
    }
    fs::create_dir_all(&staged)
        .with_context(|| format!("创建恢复暂存目录失败: {}", staged.display()))?;
    let mut copied = 0usize;
    for entry in &manifest.files {
        if !is_backup_entry_name(&entry.name) {
            continue;
        }
        let target = staged.join(&entry.name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("创建暂存子目录失败: {}", parent.display()))?;
        }
        fs::copy(backup_dir.join(&entry.name), &target)
            .with_context(|| format!("暂存 {} 失败", entry.name))?;
        copied += 1;
    }
    let name = staged
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    write_text_atomic(&data.join(RESTORE_MARKER_FILE), &name)?;
    Ok(RestoreReport {
        staged,
        files: copied,
        created_at: manifest.created_at,
    })
}

/// Consume `<data>/restore-pending.txt`: move the current core files aside as
/// `pre-restore-<stamp>/`, then copy the staged backup into place. Returns a
/// notice for the notification centre when something was restored.
pub(in crate::persist) fn apply_pending_restore(dir: &Path) -> Option<String> {
    let marker = dir.join(RESTORE_MARKER_FILE);
    let name = match fs::read_to_string(&marker) {
        Ok(name) => name.trim().to_string(),
        Err(_) => return None,
    };
    // 先清标记：即使下面复制失败，也不要每次启动都重放同一份可能已坏的包。
    let _ = fs::remove_file(&marker);
    if name.is_empty() {
        return None;
    }
    let staged = dir.join(&name);
    if !staged.is_dir() {
        return Some(format!("恢复包 {name} 不存在，已跳过恢复"));
    }
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let pre = dir.join(format!("pre-restore-{stamp}"));
    let mut moved = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for name in backup_core_file_names() {
        let from = staged.join(name);
        if !from.is_file() {
            continue;
        }
        let target = dir.join(name);
        if target.is_file() {
            if let Err(e) = fs::create_dir_all(&pre) {
                failures.push(format!("无法创建 {}: {e}", pre.display()));
            } else if let Err(e) = fs::rename(&target, pre.join(name)) {
                failures.push(format!("移开旧 {name} 失败: {e}"));
            }
        }
        match fs::copy(&from, &target) {
            Ok(_) => moved += 1,
            Err(e) => failures.push(format!("恢复 {name} 失败: {e}")),
        }
    }
    // 分片目录整体处理：现有分片先移开（即使恢复的是没有分片目录的旧备份），
    // 再把恢复包里的分片拷回来。
    let current_shards = dir.join(AGENT_MESSAGES_DIR);
    let staged_shards = staged.join(AGENT_MESSAGES_DIR);
    if current_shards.is_dir() {
        if let Err(e) = fs::create_dir_all(&pre) {
            failures.push(format!("无法创建 {}: {e}", pre.display()));
        } else if let Err(e) = fs::rename(&current_shards, pre.join(AGENT_MESSAGES_DIR)) {
            failures.push(format!("移开旧会话分片失败: {e}"));
        }
    }
    if staged_shards.is_dir() {
        if let Err(e) = fs::create_dir_all(&current_shards) {
            failures.push(format!("创建会话分片目录失败: {e}"));
        } else if let Ok(entries) = fs::read_dir(&staged_shards) {
            for entry in entries.filter_map(|entry| entry.ok()) {
                let from = entry.path();
                let Some(file_name) = from.file_name().map(|name| name.to_os_string()) else {
                    continue;
                };
                if !from.is_file() {
                    continue;
                }
                match fs::copy(&from, current_shards.join(&file_name)) {
                    Ok(_) => moved += 1,
                    Err(e) => failures.push(format!(
                        "恢复会话分片 {} 失败: {e}",
                        file_name.to_string_lossy()
                    )),
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&staged);
    let mut notice =
        format!("已从备份包 {name} 恢复 {moved} 个文件；旧文件保留在 pre-restore-{stamp}");
    if !failures.is_empty() {
        notice = format!("{notice}；失败项：{}", failures.join("；"));
    }
    Some(notice)
}
