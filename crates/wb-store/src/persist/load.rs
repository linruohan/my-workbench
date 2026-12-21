//! 快照加载、损坏隔离与备份恢复。

use super::*;

pub fn load_store() -> Result<MemoryWorkbenchRepository> {
    let (repo, notice, _) = load_store_detailed();
    if let Some(notice) = notice {
        log::warn!("workbench.json 载入异常: {notice}");
    }
    Ok(repo)
}

/// Load the snapshot, isolating a corrupt `workbench.json` instead of silently
/// starting from an empty repository (which the next save would then persist,
/// destroying the user's data).
///
/// Order: parse the file → on failure move it aside as
/// `workbench.corrupt-<stamp>.json` → restore the newest parseable
/// `workbench.bak.*.json` and write it back → otherwise start empty with the
/// corrupt file still preserved on disk.
///
/// Returns the repository, a human-readable notice when anything out of the
/// ordinary happened, and whether the file could not even be *read* (in which
/// case the caller must not write the empty repository back).
pub fn load_store_detailed() -> (MemoryWorkbenchRepository, Option<String>, bool) {
    match acquire_store_io_lock() {
        Ok(_io) => load_store_detailed_unlocked(),
        Err(e) => (
            MemoryWorkbenchRepository::new(),
            Some(format!("无法锁定工作台数据：{e}")),
            true,
        ),
    }
}

pub(in crate::persist) fn load_store_detailed_unlocked()
-> (MemoryWorkbenchRepository, Option<String>, bool) {
    match store_path() {
        Ok(path) => load_store_at(&path),
        Err(e) => (
            MemoryWorkbenchRepository::new(),
            Some(format!("无法定位数据目录：{e}")),
            true,
        ),
    }
}

/// Apply a staged restore. Only the app-startup path calls this: a background
/// sub-agent that re-reads the store mid-run must not swap files underneath
/// the running window.
pub fn apply_pending_restore_on_startup() -> Option<String> {
    store_path()
        .ok()
        .and_then(|path| path.parent().and_then(apply_pending_restore))
}

pub(in crate::persist) fn load_store_at(
    path: &Path,
) -> (MemoryWorkbenchRepository, Option<String>, bool) {
    let mut repo = MemoryWorkbenchRepository::new();
    if !path.exists() {
        return (repo, None, false);
    }
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            return (
                repo,
                Some(format!(
                    "读取 workbench.json 失败：{e}。本次以空库启动，磁盘上的文件未被改动。"
                )),
                true,
            );
        }
    };
    if text.trim().is_empty() {
        return (repo, None, false);
    }
    match serde_json::from_str::<WorkbenchSnapshot>(&text) {
        Ok(mut snap) => {
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            let transcripts = load_agent_messages(dir);
            // 旧格式把消息写在主文件里：两边合并（侧文件更新，同名覆盖），
            // 然后立刻迁移到侧文件，主文件不再携带消息。
            let legacy = std::mem::take(&mut snap.agent_messages);
            let legacy_count = legacy.len();
            let mut by_id: HashMap<String, AgentMessage> =
                legacy.into_iter().map(|m| (m.id.clone(), m)).collect();
            let mut sidecar_count = 0usize;
            for message in transcripts.messages {
                sidecar_count += 1;
                by_id.insert(message.id.clone(), message);
            }
            snap.agent_messages = by_id.into_values().collect();
            let needs_migration = legacy_count > 0 || transcripts.needs_write;
            repo.import_snapshot(snap);
            let mut notice = transcripts.notice;
            if needs_migration {
                log::info!(
                    "会话迁移：主文件 {legacy_count} 条，侧文件 {sidecar_count} 条 → {AGENT_MESSAGES_FILE}"
                );
                repo.mark_agent_messages_dirty();
                let serial = repo.agent_messages_serial();
                match save_snapshot_into(dir, repo.export_snapshot(), serial) {
                    Ok(_) => {
                        repo.clear_dirty();
                        repo.clear_message_dirty();
                    }
                    Err(e) => {
                        let line = format!("会话迁移写盘失败（{e}），下次保存会重试");
                        notice = Some(match notice {
                            Some(prev) => format!("{prev} {line}"),
                            None => line,
                        });
                    }
                }
            }
            // 用户把另一台机器的快照放进数据目录时，启动先合并再改名留档。
            if let Some(line) = super::peer::apply_peer_file_on_load(&mut repo, dir) {
                log::info!("{line}");
                notice = Some(match notice {
                    Some(prev) => format!("{prev} {line}"),
                    None => line,
                });
            }
            (repo, notice, false)
        }
        Err(err) => {
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            let quarantined = quarantine_corrupt(path, dir);
            let isolated = match &quarantined {
                Ok(dest) => format!("已另存为 {}", dest.display()),
                Err(e) => format!("另存损坏文件失败（{e}），原文件保持不动"),
            };
            let restored = restore_from_backups(&mut repo, dir);
            let notice = match restored {
                Some(bak) => {
                    // 把恢复出的快照写回主文件，避免下次启动再走一遍恢复。
                    let rewritten = serde_json::to_string(&repo.export_snapshot())
                        .ok()
                        .is_some_and(|json| write_text_atomic(path, &json).is_ok());
                    format!(
                        "workbench.json 解析失败（{err}），{isolated}；已从备份 {} 恢复{}。",
                        bak.display(),
                        if rewritten {
                            ""
                        } else {
                            "到内存（写回失败，请手动检查磁盘）"
                        }
                    )
                }
                None => format!(
                    "workbench.json 解析失败（{err}），{isolated}；没有可用的滚动备份，本次以空库启动。"
                ),
            };
            (repo, Some(notice), false)
        }
    }
}

fn quarantine_corrupt(path: &Path, dir: &Path) -> Result<PathBuf> {
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let mut dest = dir.join(format!("workbench.corrupt-{stamp}.json"));
    let mut n = 1usize;
    while dest.exists() {
        dest = dir.join(format!("workbench.corrupt-{stamp}-{n}.json"));
        n += 1;
    }
    fs::rename(path, &dest).with_context(|| format!("隔离损坏快照失败: {}", path.display()))?;
    prune_corrupt(dir);
    Ok(dest)
}

/// Keep the most recent few quarantined files; older ones only cost disk.
fn prune_corrupt(dir: &Path) {
    prune_corrupt_with_prefix(dir, "workbench.corrupt-", 5);
}

pub(in crate::persist) fn prune_corrupt_with_prefix(dir: &Path, prefix: &str, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(prefix) && n.ends_with(".json"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    while files.len() > keep {
        let _ = fs::remove_file(files.remove(0));
    }
}

/// Newest-first walk over `workbench.bak.*.json`, returning the first snapshot
/// that parses.
fn restore_from_backups(repo: &mut MemoryWorkbenchRepository, dir: &Path) -> Option<PathBuf> {
    for path in list_backups(dir).into_iter().rev() {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        if let Ok(snap) = serde_json::from_str::<WorkbenchSnapshot>(&text) {
            repo.import_snapshot(snap);
            return Some(path);
        }
    }
    None
}
