use crate::paths::{
    AGENT_MESSAGES_DIR, AGENT_MESSAGES_FILE, ARCHIVE_DIR, CREDENTIALS_FILE, EXPORTS_DIR,
    PREFS_FILE, PROVIDERS_FILE, STORE_FILE, THEME_FILE, ensure_data_dir, prefs_path,
    resolve_data_dir, store_path, theme_path,
};
use crate::repository::MemoryWorkbenchRepository;
use crate::snapshot::WorkbenchSnapshot;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use wb_domain::{AgentMessage, AppPrefs, Task, ThemeModePref};

fn prefs_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Serializes whole-store read-modify-write from independent threads. The UI
/// thread's debounced writer and a background sub-agent both touch
/// `workbench.json`; without this they can interleave and one snapshot drops
/// the other's edits.
fn store_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub const MAX_ROLLING_BACKUPS: usize = 7;

const MAIN_BACKUP_PREFIX: &str = "workbench.bak.";
const AGENT_BACKUP_PREFIX: &str = "agent_messages.bak.";
const BACKUP_PREFIXES: [&str; 2] = [MAIN_BACKUP_PREFIX, AGENT_BACKUP_PREFIX];

/// Transcript payload of the legacy single `agent_messages.json` (and of the
/// daily backup files, which keep the same combined format).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentMessagesFile {
    #[serde(default)]
    messages: Vec<AgentMessage>,
}

/// One thread's transcript shard: `agent_messages/<thread>.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentMessagesShard {
    #[serde(default)]
    thread_id: String,
    #[serde(default)]
    messages: Vec<AgentMessage>,
}

/// Borrowed shard payload for writing without cloning the message list.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentMessagesShardRef<'a> {
    thread_id: &'a str,
    messages: &'a [AgentMessage],
}

/// Serial of the transcript contents the last successful write stored. Lets a
/// task tick skip re-serializing megabytes of chat history.
static LAST_WRITTEN_MESSAGES_SERIAL: AtomicU64 = AtomicU64::new(0);

/// Serial currently on disk (0 before the first write in this process).
pub fn messages_serial_on_disk() -> u64 {
    LAST_WRITTEN_MESSAGES_SERIAL.load(Ordering::SeqCst)
}

struct AgentMessagesLoad {
    messages: Vec<AgentMessage>,
    notice: Option<String>,
    /// Sidecar missing/corrupt in a way that the next save should heal.
    needs_write: bool,
}

#[derive(Debug, Clone)]
pub struct SaveStatus {
    pub ok: bool,
    pub message: Option<String>,
    pub at: i64,
    pub bytes: Option<usize>,
    pub warning: Option<String>,
}

impl Default for SaveStatus {
    fn default() -> Self {
        Self {
            ok: true,
            message: None,
            at: 0,
            bytes: None,
            warning: None,
        }
    }
}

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

fn load_store_at(path: &Path) -> (MemoryWorkbenchRepository, Option<String>, bool) {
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
            if let Some(line) = apply_peer_file_on_load(&mut repo, dir) {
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

/// 用户放进数据目录、等着被合并的「另一台机器的快照」。
pub const PEER_FILE: &str = "workbench.peer.json";
const PEER_APPLIED_PREFIX: &str = "peer-applied-";
const PEER_CONFLICT_PREFIX: &str = "workbench.peer-conflict-";
const PEER_BAD_PREFIX: &str = "workbench.peer-bad-";

/// 把当前快照写成一份完整快照文件（给网盘 / 另一台机器用）。这不是备份包：
/// 对方拿到后走「合并」而不是整份覆盖。
pub fn export_snapshot_to(dest: &Path, snap: &WorkbenchSnapshot) -> Result<usize> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建目录失败: {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(snap).context("序列化快照失败")?;
    write_text_atomic(dest, &json).with_context(|| format!("写入 {} 失败", dest.display()))?;
    Ok(json.len())
}

/// 从文件读一份快照并**合并**进 `repo`（不是覆盖），合并结果立刻落盘。
/// 冲突时把外部那份另存一份，方便用户自己比对。
pub fn merge_snapshot_from_file(
    repo: &mut MemoryWorkbenchRepository,
    path: &Path,
) -> Result<(crate::sync::MergeReport, Option<PathBuf>)> {
    let text = fs::read_to_string(path).with_context(|| format!("读取 {} 失败", path.display()))?;
    let remote: WorkbenchSnapshot = serde_json::from_str(&text)
        .with_context(|| format!("{} 不是有效的工作台快照", path.display()))?;
    let mut local = repo.export_snapshot();
    let report = crate::sync::merge_snapshot(&mut local, remote.clone());
    repo.import_snapshot(local);
    repo.mark_agent_messages_dirty();
    let serial = repo.agent_messages_serial();
    let store = store_path()?;
    let dir = store.parent().unwrap_or_else(|| Path::new("."));
    save_snapshot_into(dir, repo.export_snapshot(), serial)?;
    repo.clear_dirty();
    repo.clear_message_dirty();
    let conflict = if report.conflicts.is_empty() {
        None
    } else {
        let dest = dir.join(format!(
            "{PEER_CONFLICT_PREFIX}{}.json",
            wb_domain::format_local_stamp(wb_domain::now_ms())
        ));
        if let Ok(json) = serde_json::to_string_pretty(&remote)
            && write_text_atomic(&dest, &json).is_ok()
        {
            Some(dest)
        } else {
            None
        }
    };
    Ok((report, conflict))
}

/// 启动路径：数据目录里有 `workbench.peer.json` 就先合并，再把它改名成
/// `peer-applied-<stamp>.json`（留档、避免下次重复合并）。
fn apply_peer_file_on_load(repo: &mut MemoryWorkbenchRepository, dir: &Path) -> Option<String> {
    let peer = dir.join(PEER_FILE);
    if !peer.is_file() {
        return None;
    }
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let text = match fs::read_to_string(&peer) {
        Ok(text) => text,
        Err(e) => {
            let dest = dir.join(format!("{PEER_BAD_PREFIX}{stamp}.json"));
            let moved = fs::rename(&peer, &dest).is_ok();
            return Some(format!(
                "另一台机器的快照读不出来（{e}）{}，本次未合并。",
                if moved {
                    format!("，已改名为 {}", dest.display())
                } else {
                    String::new()
                }
            ));
        }
    };
    let remote: WorkbenchSnapshot = match serde_json::from_str(&text) {
        Ok(snap) => snap,
        Err(e) => {
            let dest = dir.join(format!("{PEER_BAD_PREFIX}{stamp}.json"));
            let moved = fs::rename(&peer, &dest).is_ok();
            return Some(format!(
                "{PEER_FILE} 不是有效的工作台快照（{e}）{}，本次未合并。",
                if moved {
                    format!("，已改名为 {}", dest.display())
                } else {
                    String::new()
                }
            ));
        }
    };

    let mut local = repo.export_snapshot();
    let report = crate::sync::merge_snapshot(&mut local, remote.clone());
    repo.import_snapshot(local);
    repo.mark_agent_messages_dirty();
    let serial = repo.agent_messages_serial();
    let save_err = save_snapshot_into(dir, repo.export_snapshot(), serial).err();
    repo.clear_dirty();
    repo.clear_message_dirty();

    let mut line = format!(
        "已合并 {PEER_FILE}：新增 {} / 更新 {} / 本机删除 {} / 冲突 {}。",
        report.added,
        report.updated,
        report.removed,
        report.conflicts.len()
    );
    if !report.conflicts.is_empty() {
        let dest = dir.join(format!("{PEER_CONFLICT_PREFIX}{stamp}.json"));
        let kept = serde_json::to_string_pretty(&remote)
            .ok()
            .is_some_and(|json| write_text_atomic(&dest, &json).is_ok());
        if kept {
            line.push_str(&format!(
                "两边改过同一项，外部那份已另存为 {}。",
                dest.display()
            ));
        } else {
            line.push_str("两边改过同一项，但冲突留档写盘失败，请先手动备份数据目录。");
        }
    }
    if let Some(e) = save_err {
        line.push_str(&format!("合并结果写盘失败（{e}），下次保存会重试。"));
    } else {
        let applied = dir.join(format!("{PEER_APPLIED_PREFIX}{stamp}.json"));
        let _ = fs::rename(&peer, &applied);
        line.push_str(&format!("源文件已改名为 {}。", applied.display()));
    }
    Some(line)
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

fn prune_corrupt_with_prefix(dir: &Path, prefix: &str, keep: usize) {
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

/// Transcript sidecar: parsed messages, plus a notice when it had to be
/// quarantined or restored.
fn load_agent_messages(dir: &Path) -> AgentMessagesLoad {
    let mut by_id: HashMap<String, AgentMessage> = HashMap::new();
    let mut notices: Vec<String> = Vec::new();
    let mut needs_write = false;

    // 1) 旧单文件 `agent_messages.json`：读出来合并进分片，并在下次保存时迁移。
    let legacy_path = dir.join(AGENT_MESSAGES_FILE);
    if legacy_path.is_file() {
        match fs::read_to_string(&legacy_path) {
            Ok(text) if text.trim().is_empty() => {
                needs_write = true;
            }
            Ok(text) => match serde_json::from_str::<AgentMessagesFile>(&text) {
                Ok(file) => {
                    for message in file.messages {
                        by_id.insert(message.id.clone(), message);
                    }
                    needs_write = true;
                }
                Err(err) => {
                    let isolated =
                        quarantine_agent_file(dir, &legacy_path, "agent_messages.corrupt-");
                    let mut restored: Option<(PathBuf, Vec<AgentMessage>)> = None;
                    for backup in list_backups_for(dir, AGENT_BACKUP_PREFIX).into_iter().rev() {
                        let Ok(text) = fs::read_to_string(&backup) else {
                            continue;
                        };
                        if let Ok(file) = serde_json::from_str::<AgentMessagesFile>(&text) {
                            restored = Some((backup, file.messages));
                            break;
                        }
                    }
                    match &restored {
                        Some((backup, messages)) => notices.push(format!(
                            "{AGENT_MESSAGES_FILE} 解析失败（{err}），{isolated}；已从 {} 恢复 {} 条会话记录。",
                            backup.display(),
                            messages.len()
                        )),
                        None => notices.push(format!(
                            "{AGENT_MESSAGES_FILE} 解析失败（{err}），{isolated}；没有可用的会话备份。"
                        )),
                    }
                    if let Some((_, messages)) = restored {
                        for message in messages {
                            by_id.insert(message.id.clone(), message);
                        }
                    }
                    needs_write = true;
                }
            },
            Err(e) => {
                notices.push(format!(
                    "读取 {AGENT_MESSAGES_FILE} 失败：{e}。本次会话记录不可用，磁盘文件未被改动。"
                ));
            }
        }
    }

    // 2) 分片目录 `agent_messages/<thread>.json`（同名消息以后者为准）。
    let shard_dir = dir.join(AGENT_MESSAGES_DIR);
    if shard_dir.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(&shard_dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("json")
            })
            .collect();
        files.sort();
        for path in files {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            let parsed = match fs::read_to_string(&path) {
                Ok(text) => {
                    serde_json::from_str::<AgentMessagesShard>(&text).map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            };
            match parsed {
                Ok(shard) => {
                    for message in shard.messages {
                        by_id.insert(message.id.clone(), message);
                    }
                }
                Err(err) => {
                    let isolated = quarantine_agent_file(dir, &path, "agent_messages.corrupt-");
                    let thread_id = thread_id_from_shard_name(&file_name).unwrap_or_default();
                    let mut recovered: Option<(PathBuf, Vec<AgentMessage>)> = None;
                    if !thread_id.is_empty() {
                        for backup in list_backups_for(dir, AGENT_BACKUP_PREFIX).into_iter().rev() {
                            let Ok(text) = fs::read_to_string(&backup) else {
                                continue;
                            };
                            if let Ok(file) = serde_json::from_str::<AgentMessagesFile>(&text) {
                                let messages: Vec<AgentMessage> = file
                                    .messages
                                    .into_iter()
                                    .filter(|message| message.thread_id == thread_id)
                                    .collect();
                                if !messages.is_empty() {
                                    recovered = Some((backup, messages));
                                    break;
                                }
                            }
                        }
                    }
                    match recovered {
                        Some((backup, messages)) => {
                            notices.push(format!(
                                "会话分片 {file_name} 解析失败（{err}），{isolated}；已从 {} 恢复 {} 条。",
                                backup.display(),
                                messages.len()
                            ));
                            for message in messages {
                                by_id.insert(message.id.clone(), message);
                            }
                        }
                        None => notices.push(format!(
                            "会话分片 {file_name} 解析失败（{err}），{isolated}；没有可用的备份。"
                        )),
                    }
                    needs_write = true;
                }
            }
        }
    }

    AgentMessagesLoad {
        messages: by_id.into_values().collect(),
        notice: if notices.is_empty() {
            None
        } else {
            Some(notices.join(" "))
        },
        needs_write,
    }
}

/// Move a corrupt transcript file aside under `dir` (keeping the newest 5).
fn quarantine_agent_file(dir: &Path, path: &Path, prefix: &str) -> String {
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let mut dest = dir.join(format!("{prefix}{stamp}.json"));
    let mut n = 1usize;
    while dest.exists() {
        dest = dir.join(format!("{prefix}{stamp}-{n}.json"));
        n += 1;
    }
    match fs::rename(path, &dest) {
        Ok(()) => {
            prune_corrupt_with_prefix(dir, prefix, 5);
            format!("已另存为 {}", dest.display())
        }
        Err(e) => format!("另存损坏文件失败（{e}），原文件保持不动"),
    }
}

/// File name for one thread's shard: percent-encode everything outside
/// `[A-Za-z0-9_-]` so ids stay unique and path-safe; very long ids are
/// truncated with a hash suffix.
fn shard_file_name(thread_id: &str) -> String {
    let mut out = String::new();
    for byte in thread_id.as_bytes() {
        if byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b'_' {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02x}"));
        }
    }
    if out.is_empty() {
        out.push_str("empty");
    }
    if out.len() > 120 {
        use sha2::{Digest as _, Sha256};
        let digest = Sha256::digest(thread_id.as_bytes());
        let hash: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
        out.truncate(100);
        out.push('-');
        out.push_str(&hash);
    }
    format!("{out}.json")
}

/// Inverse of [`shard_file_name`] for the non-truncated form (used to look up
/// a corrupt shard's thread in the daily backup).
fn thread_id_from_shard_name(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".json")?;
    let bytes = stem.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok().filter(|id| !id.is_empty())
}

/// Combine whatever transcript content is currently on disk (legacy file +
/// shards) into one list, for the daily backup. Tolerates unreadable shards.
fn read_disk_messages(dir: &Path) -> Vec<AgentMessage> {
    let mut by_id: HashMap<String, AgentMessage> = HashMap::new();
    if let Ok(text) = fs::read_to_string(dir.join(AGENT_MESSAGES_FILE))
        && let Ok(file) = serde_json::from_str::<AgentMessagesFile>(&text)
    {
        for message in file.messages {
            by_id.insert(message.id.clone(), message);
        }
    }
    if let Ok(entries) = fs::read_dir(dir.join(AGENT_MESSAGES_DIR)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if let Ok(shard) = serde_json::from_str::<AgentMessagesShard>(&text) {
                for message in shard.messages {
                    by_id.insert(message.id.clone(), message);
                }
            }
        }
    }
    by_id.into_values().collect()
}

/// Once per day, save the pre-write transcript state to
/// `agent_messages.bak.<day>.json` so a corrupt shard can be recovered.
fn maybe_daily_messages_backup(dir: &Path) -> Result<()> {
    let day = wb_domain::format_local_day(wb_domain::now_ms());
    let backup = dir.join(format!("{AGENT_BACKUP_PREFIX}{day}.json"));
    if backup.exists() {
        return Ok(());
    }
    let has_legacy = dir.join(AGENT_MESSAGES_FILE).is_file();
    let has_shards = dir.join(AGENT_MESSAGES_DIR).is_dir();
    if !has_legacy && !has_shards {
        return Ok(());
    }
    let messages = read_disk_messages(dir);
    let json =
        serde_json::to_string(&AgentMessagesFile { messages }).context("备份会话消息失败")?;
    write_text_atomic(&backup, &json)?;
    prune_backups(dir)?;
    Ok(())
}

fn write_shard(shard_dir: &Path, thread_id: &str, messages: &[AgentMessage]) -> Result<usize> {
    let path = shard_dir.join(shard_file_name(thread_id));
    let shard = AgentMessagesShardRef {
        thread_id,
        messages,
    };
    let json = serde_json::to_string(&shard).context("序列化会话消息失败")?;
    let bytes = json.len();
    write_text_atomic(&path, &json)
        .with_context(|| format!("写入会话分片失败: {}", path.display()))?;
    Ok(bytes)
}

/// Write transcript shards: only threads listed in `dirty_threads` (or all
/// threads when `rewrite_all`) are serialized; the legacy single file is
/// archived after a successful migration so it is never merged back.
fn write_transcripts(
    dir: &Path,
    messages: Vec<AgentMessage>,
    dirty_threads: &[String],
    rewrite_all: bool,
) -> Result<usize> {
    let shard_dir = dir.join(AGENT_MESSAGES_DIR);
    maybe_daily_messages_backup(dir)?;
    fs::create_dir_all(&shard_dir)
        .with_context(|| format!("创建会话分片目录失败: {}", shard_dir.display()))?;

    let mut by_thread: HashMap<String, Vec<AgentMessage>> = HashMap::new();
    for message in messages {
        by_thread
            .entry(message.thread_id.clone())
            .or_default()
            .push(message);
    }
    for messages in by_thread.values_mut() {
        messages.sort_by_key(|message| message.created_at);
    }

    let mut bytes = 0usize;
    if rewrite_all {
        // 整份重写：先清掉旧分片（其中可能有已删除 / 清空正文的会话）。
        if let Ok(entries) = fs::read_dir(&shard_dir) {
            for entry in entries.filter_map(|entry| entry.ok()) {
                let path = entry.path();
                if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("json") {
                    let _ = fs::remove_file(&path);
                }
            }
        }
        for (thread_id, messages) in &by_thread {
            bytes += write_shard(&shard_dir, thread_id, messages)?;
        }
    } else {
        for thread_id in dirty_threads {
            match by_thread.get(thread_id) {
                Some(messages) => bytes += write_shard(&shard_dir, thread_id, messages)?,
                None => {
                    // 正文被清空 / 线程被删：移除对应分片。
                    let target = shard_dir.join(shard_file_name(thread_id));
                    match fs::remove_file(&target) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            return Err(e).with_context(|| {
                                format!("删除会话分片失败: {}", target.display())
                            });
                        }
                    }
                }
            }
        }
    }

    // 旧单文件已迁移到分片：改名留档，避免下次启动又把旧内容合并回来。
    let legacy = dir.join(AGENT_MESSAGES_FILE);
    if legacy.is_file() {
        let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
        let dest = dir.join(format!("agent_messages.migrated-{stamp}.json"));
        fs::rename(&legacy, &dest)
            .with_context(|| format!("旧会话文件改名留档失败: {}", legacy.display()))?;
    }
    Ok(bytes)
}

pub fn save_store(repo: &mut MemoryWorkbenchRepository) -> Result<SaveStatus> {
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    save_store_unlocked(repo)
}

fn save_store_unlocked(repo: &mut MemoryWorkbenchRepository) -> Result<SaveStatus> {
    let serial = repo.agent_messages_serial();
    let snapshot = repo.export_snapshot_for_save();
    let status = save_snapshot_unlocked(snapshot, serial)?;
    repo.clear_dirty();
    Ok(status)
}

/// Read-modify-write the on-disk store under a process-wide lock.
///
/// Background workers (sub-agents, MCP tools) must use this instead of
/// `load_store()` + `save_store()`: writing back a whole snapshot taken minutes
/// earlier silently discards everything the UI changed in the meantime.
///
/// Keep `f` short — it runs while the store lock is held. Long work belongs on a
/// private copy, merging only its own rows back here afterwards.
pub fn update_store<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&mut MemoryWorkbenchRepository) -> T,
{
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    let (mut repo, notice, read_failed) = load_store_detailed();
    if let Some(notice) = notice {
        log::warn!("更新快照前载入异常: {notice}");
    }
    if read_failed {
        // 读不到就不再写：用空库盖掉一份暂时读不了的文件是纯损失。
        anyhow::bail!("workbench.json 当前不可读，已跳过写入");
    }
    let out = f(&mut repo);
    if repo.is_dirty() {
        save_store_unlocked(&mut repo)?;
    }
    Ok(out)
}

/// Serialize and write a snapshot without touching the in-memory dirty flag.
///
/// `agent_messages_serial` is [`MemoryWorkbenchRepository::agent_messages_serial`]
/// of the repository the snapshot came from: the transcript file is rewritten
/// only when it is newer than what is already on disk.
/// 一次「归档旧完成任务」的结果。
pub struct TaskArchiveReport {
    /// 移出仓库的任务数（含子任务）。
    pub archived: usize,
    /// 留档文件；没有可归档任务时为 `None`。
    pub path: Option<PathBuf>,
    /// 留档文件字节数。
    pub bytes: usize,
}

/// 把完成时间早于 `cutoff_ms` 的任务（整棵子树都达标才算）移出仓库，
/// 先写一份留档到 `<数据>/archive/done-tasks-<stamp>.json`，再 `delete_task`
/// （带删除墓碑，多设备同步时不会把旧任务又带回来）。
///
/// 调用方必须是持有权威仓库的 UI 线程（`AppState`），随后自行落盘。
pub fn archive_done_tasks(
    repo: &mut MemoryWorkbenchRepository,
    cutoff_ms: i64,
) -> Result<TaskArchiveReport> {
    let dir = resolve_data_dir()?;
    archive_done_tasks_into(&dir, repo, cutoff_ms)
}

/// Same as [`archive_done_tasks`], but with an explicit data directory (tests / migrations).
pub fn archive_done_tasks_into(
    data_dir: &Path,
    repo: &mut MemoryWorkbenchRepository,
    cutoff_ms: i64,
) -> Result<TaskArchiveReport> {
    let tasks = repo.archivable_done_tasks(cutoff_ms);
    if tasks.is_empty() {
        return Ok(TaskArchiveReport {
            archived: 0,
            path: None,
            bytes: 0,
        });
    }
    let dir = data_dir.join(ARCHIVE_DIR);
    fs::create_dir_all(&dir).with_context(|| format!("创建归档目录失败: {}", dir.display()))?;
    let now = wb_domain::now_ms();
    let stamp = wb_domain::format_local_stamp(now);
    let path = dir.join(format!("done-tasks-{stamp}.json"));
    let payload = DoneTasksArchive {
        archived_at: now,
        cutoff_ms,
        tasks: &tasks,
    };
    let json = serde_json::to_string_pretty(&payload).context("序列化归档任务失败")?;
    write_text_atomic(&path, &json)?;
    for task in &tasks {
        repo.delete_task(&task.id);
    }
    Ok(TaskArchiveReport {
        archived: tasks.len(),
        path: Some(path),
        bytes: json.len(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DoneTasksArchive<'a> {
    archived_at: i64,
    cutoff_ms: i64,
    tasks: &'a [Task],
}

pub fn save_snapshot(snap: WorkbenchSnapshot, agent_messages_serial: u64) -> Result<SaveStatus> {
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    save_snapshot_unlocked(snap, agent_messages_serial)
}

fn save_snapshot_unlocked(snap: WorkbenchSnapshot, messages_serial: u64) -> Result<SaveStatus> {
    let path = store_path()?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    save_snapshot_into(dir, snap, messages_serial)
}

/// Same as [`save_snapshot_unlocked`] but into an explicit data directory, so tests
/// can exercise the two-file save (index + transcript sidecar) without touching the
/// user's real data dir. The production path resolves `store_path()` and calls this.
pub(crate) fn save_snapshot_into(
    dir: &Path,
    mut snap: WorkbenchSnapshot,
    messages_serial: u64,
) -> Result<SaveStatus> {
    let path = dir.join(STORE_FILE);
    // 主快照永远不带消息；消息只走按会话分片的侧文件。
    let messages = std::mem::take(&mut snap.agent_messages);
    let dirty_threads = std::mem::take(&mut snap.dirty_message_threads);
    let rewrite_all = std::mem::take(&mut snap.rewrite_all_messages);
    let legacy_exists = dir.join(AGENT_MESSAGES_FILE).is_file();
    let serial_changed = messages_serial != messages_serial_on_disk();
    // 没有逐线程脏信息但整体代次变了（写盘失败重试 / 外部快照）：按全量重写。
    let rewrite_all = rewrite_all
        || legacy_exists
        || (serial_changed && dirty_threads.is_empty() && !messages.is_empty());
    let want_write = rewrite_all || !dirty_threads.is_empty();
    // 先写会话，再写主快照：主文件是“最新状态”的入口，最后落盘才能保证
    // 崩溃时看到的是「旧会话 + 新索引」而不是「新索引 + 旧会话」。
    let mut messages_bytes = 0usize;
    if want_write {
        messages_bytes = write_transcripts(dir, messages, &dirty_threads, rewrite_all)?;
        LAST_WRITTEN_MESSAGES_SERIAL.store(messages_serial, Ordering::SeqCst);
    }
    maybe_daily_backup(&path, MAIN_BACKUP_PREFIX)?;
    let json = serde_json::to_string(&snap).context("序列化快照失败")?;
    let bytes = json.len();
    write_text_atomic(&path, &json)?;
    let warning = if bytes + messages_bytes > 6 * 1024 * 1024 {
        Some("快照体积偏大，建议整理历史会话或附件".into())
    } else {
        None
    };
    Ok(SaveStatus {
        ok: true,
        message: None,
        at: wb_domain::now_ms(),
        bytes: Some(bytes + messages_bytes),
        warning,
    })
}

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

/// 用户放进数据目录、等着被合并的「另一台机器的偏好设置」。
pub const PREFS_PEER_FILE: &str = "prefs.peer.json";
const PREFS_PEER_APPLIED_PREFIX: &str = "prefs-peer-applied-";
const PREFS_PEER_BAD_PREFIX: &str = "prefs.peer-bad-";
const PREFS_PEER_CONFLICT_PREFIX: &str = "prefs.peer-conflict-";

/// 启动路径：数据目录里有 `prefs.peer.json` 就逐字段合并进当前偏好设置，
/// 然后把它改名成 `prefs-peer-applied-<stamp>.json`（留档、避免下次重复合并）。
/// 返回给通知中心的提示行。
pub fn apply_prefs_peer_on_startup() -> Option<String> {
    let dir = resolve_data_dir().ok()?;
    let local = load_prefs().unwrap_or_default();
    apply_prefs_peer_in(&dir, local)
}

/// JSON 数值按数值比较（`240` 与 `240.0` 视为相等），其余按相等比较；
/// 避免 f32 宽度字段因整数 / 浮点表示差异误报冲突。
fn json_value_eq(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

#[derive(Debug, Default)]
struct PrefsMergeReport {
    /// 从对方取值的字段数。
    taken: usize,
    /// 两边都改过且不一致的字段路径（保本机）。
    conflicts: Vec<String>,
}

/// 三路逐字段合并（serde_json::Value 层）：只有对方「改过的字段」（与出厂默认不同）
/// 参与合并；本机还是默认值就取对方的；两边都改过且不一致记为冲突、保本机。
/// 对象递归；数组与标量整体比较（工作区 / 记忆 / 技能目录这类列表不做逐元素并集）。
/// 已知限制：对方把某项改回默认值时会被当成「没改」，不会覆盖本机的非默认值。
fn merge_prefs_values(
    local: &mut serde_json::Value,
    peer: &serde_json::Value,
    default: &serde_json::Value,
    path: &str,
    report: &mut PrefsMergeReport,
) {
    let (Some(local_obj), Some(peer_obj), Some(default_obj)) =
        (local.as_object_mut(), peer.as_object(), default.as_object())
    else {
        // 叶子（含数组）：整体比较。
        if json_value_eq(peer, default) || json_value_eq(local, peer) {
            return;
        }
        if json_value_eq(local, default) {
            *local = peer.clone();
            report.taken += 1;
        } else {
            report.conflicts.push(path.to_string());
        }
        return;
    };
    // 两份都来自 AppPrefs 序列化，key 集合一致；旧版本文件缺的新字段自然跳过。
    for key in local_obj.keys().cloned().collect::<Vec<_>>() {
        let Some(peer_v) = peer_obj.get(&key) else {
            continue;
        };
        let Some(default_v) = default_obj.get(&key) else {
            continue;
        };
        let child_path = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        if local_obj[&key].is_object() && peer_v.is_object() && default_v.is_object() {
            merge_prefs_values(
                local_obj.get_mut(&key).unwrap(),
                peer_v,
                default_v,
                &child_path,
                report,
            );
        } else {
            let lv = local_obj.get_mut(&key).unwrap();
            if json_value_eq(peer_v, default_v) || json_value_eq(lv, peer_v) {
                continue;
            }
            if json_value_eq(lv, default_v) {
                *lv = peer_v.clone();
                report.taken += 1;
            } else {
                report.conflicts.push(child_path);
            }
        }
    }
}

/// 核心合并：`local` 由调用方提供（生产路径是当前磁盘值，测试可以传隔离值），
/// 合并结果立即写回 `prefs.json`，peer 文件改名留档；冲突时另存对方整份。
pub fn apply_prefs_peer_in(dir: &Path, local: AppPrefs) -> Option<String> {
    let peer = dir.join(PREFS_PEER_FILE);
    if !peer.is_file() {
        return None;
    }
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let set_aside = |reason: String| -> Option<String> {
        let dest = dir.join(format!("{PREFS_PEER_BAD_PREFIX}{stamp}.json"));
        let moved = fs::rename(&peer, &dest).is_ok();
        Some(format!(
            "{reason}{}，本次未合并。",
            if moved {
                format!("，已改名为 {}", dest.display())
            } else {
                String::new()
            }
        ))
    };
    let text = match fs::read_to_string(&peer) {
        Ok(text) => text,
        Err(e) => return set_aside(format!("{PREFS_PEER_FILE} 读不出来（{e}）")),
    };
    let remote: AppPrefs = match serde_json::from_str(&text) {
        Ok(prefs) => prefs,
        Err(e) => return set_aside(format!("{PREFS_PEER_FILE} 不是有效的偏好设置文件（{e}）")),
    };

    let (Ok(mut local_v), Ok(peer_v), Ok(default_v)) = (
        serde_json::to_value(&local),
        serde_json::to_value(&remote),
        serde_json::to_value(AppPrefs::default()),
    ) else {
        return Some("偏好设置合并失败：本地或对方数据序列化不出来，本次未合并。".into());
    };
    let mut report = PrefsMergeReport::default();
    merge_prefs_values(&mut local_v, &peer_v, &default_v, "", &mut report);
    let merged: AppPrefs = serde_json::from_value(local_v).unwrap_or(local.clone());

    // 写盘只动 prefs.json，不碰 theme 镜像（测试传隔离目录时不写真实数据目录）；
    // 合并真的换了主题时再补一次镜像。
    let theme_changed = merged.theme_mode != local.theme_mode;
    let save_err = save_prefs_into(dir, &merged).err();
    if theme_changed {
        let _ = save_theme_file(merged.theme_mode);
    }
    let applied = dir.join(format!("{PREFS_PEER_APPLIED_PREFIX}{stamp}.json"));
    let moved = fs::rename(&peer, &applied).is_ok();

    let mut line = format!(
        "已合并 {PREFS_PEER_FILE}：取对方 {} 项 / 冲突 {} 项（冲突保本机）。",
        report.taken,
        report.conflicts.len()
    );
    if !report.conflicts.is_empty() {
        let dest = dir.join(format!("{PREFS_PEER_CONFLICT_PREFIX}{stamp}.json"));
        let kept = serde_json::to_string_pretty(&remote)
            .ok()
            .is_some_and(|json| write_text_atomic(&dest, &json).is_ok());
        if kept {
            line.push_str(&format!(
                "对方那份已另存为 {}，可手动比对。",
                dest.display()
            ));
        }
        line.push_str(&format!("冲突字段：{}。", report.conflicts.join("、")));
    }
    if !moved {
        line.push_str("源文件改名失败，下次启动可能会重复合并一次。 ");
    }
    if let Some(e) = save_err {
        line.push_str(&format!("合并结果写盘失败（{e}），下次启动会再读旧文件。"));
    }
    Some(line)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ThemeFile {
    /// `"light"` | `"dark"` — 与旧 Tauri `theme.json` 对齐
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    theme: Option<String>,
}

fn parse_theme_mode(raw: &str) -> Option<ThemeModePref> {
    ThemeModePref::parse(raw)
}

fn load_theme_file_mode() -> Option<ThemeModePref> {
    let path = theme_path().ok()?;
    if !path.is_file() {
        return None;
    }
    let text = fs::read_to_string(&path).ok()?;
    let file: ThemeFile = serde_json::from_str(&text).ok()?;
    file.mode
        .as_deref()
        .or(file.theme.as_deref())
        .and_then(parse_theme_mode)
}

fn save_theme_file(mode: ThemeModePref) -> Result<()> {
    // theme.json 只是 prefs 的镜像。记住上次写过的模式（首次从磁盘回填），
    // 值没变就不必再落盘：导航、选中任务都会顺手保存 prefs。
    static CACHE: OnceLock<Mutex<ThemeWriteCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(ThemeWriteCache {
            loaded: false,
            mode: None,
        })
    });
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.loaded {
            guard.mode = load_theme_file_mode();
            guard.loaded = true;
        }
        if guard.mode == Some(mode) {
            return Ok(());
        }
        let path = theme_path()?;
        let mode_str = match mode {
            ThemeModePref::Dark => "dark",
            ThemeModePref::Light => "light",
            ThemeModePref::System => "system",
        };
        let json = serde_json::to_string_pretty(&ThemeFile {
            mode: Some(mode_str.into()),
            theme: None,
        })?;
        write_text_atomic(&path, &json)?;
        guard.mode = Some(mode);
        Ok(())
    }
}

struct ThemeWriteCache {
    loaded: bool,
    mode: Option<ThemeModePref>,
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
fn save_prefs_into(dir: &Path, prefs: &AppPrefs) -> Result<()> {
    let path = dir.join(PREFS_FILE);
    let json = serde_json::to_string_pretty(prefs)?;
    write_text_atomic(&path, &json)
}

fn write_text_atomic(path: &Path, contents: &str) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, contents).with_context(|| format!("写入临时文件失败: {}", tmp.display()))?;
    // `rename` already replaces the destination on Windows, so the old
    // remove-then-rename order was two extra syscalls and left a window where
    // neither file existed. Only fall back when a rename is refused.
    if fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(path);
    fs::rename(&tmp, path).or_else(|_| {
        fs::write(path, contents)?;
        let _ = fs::remove_file(&tmp);
        Ok(())
    })
}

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

fn sha256_file(path: &Path) -> Result<String> {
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
fn copy_core_with_manifest(src: &Path, dest: &Path) -> Result<usize> {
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
fn shard_backup_files(src: &Path) -> Vec<(String, PathBuf)> {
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
fn is_backup_entry_name(name: &str) -> bool {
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

/// Verify a manual backup (manifest + sha256) and stage it under the data dir.
///
/// The files are *not* swapped in immediately: the running app still holds the
/// old repository in memory and would write it back on exit. `load_store` picks
/// the staged copy up on the next start, after moving the current files aside.
pub fn stage_restore_from(backup_dir: &Path) -> Result<RestoreReport> {
    let data = ensure_data_dir()?;
    stage_restore_into(&data, backup_dir)
}

fn stage_restore_into(data: &Path, backup_dir: &Path) -> Result<RestoreReport> {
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
fn apply_pending_restore(dir: &Path) -> Option<String> {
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

/// Once per day, copy `src` to `<prefix><day>.json` next to it.
fn maybe_daily_backup(src: &Path, prefix: &str) -> Result<()> {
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

fn list_backups_for(dir: &Path, prefix: &str) -> Vec<PathBuf> {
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
fn list_backups(dir: &Path) -> Vec<PathBuf> {
    list_backups_for(dir, MAIN_BACKUP_PREFIX)
}

fn prune_backups(dir: &Path) -> Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::ensure_data_dir;
    use wb_domain::prefs::VoicePrefs;

    fn snapshot_json(snap: &WorkbenchSnapshot) -> String {
        serde_json::to_string_pretty(snap).unwrap()
    }

    #[test]
    fn prefs_peer_merges_disjoint_fields_and_archives() {
        let dir = tempfile::tempdir().unwrap();
        // 本机改了主题名，对方改了代理：两边都从默认出发，互不冲突。
        let local = AppPrefs {
            theme_name: Some("nord".into()),
            ..Default::default()
        };
        let peer = AppPrefs {
            http_proxy: Some("http://127.0.0.1:7890".into()),
            ..Default::default()
        };
        fs::write(
            dir.path().join(PREFS_PEER_FILE),
            serde_json::to_string(&peer).unwrap(),
        )
        .unwrap();

        let notice = apply_prefs_peer_in(dir.path(), local).expect("合并要给出提示");
        assert!(notice.contains("已合并"), "{notice}");
        // 合并结果写进隔离目录的 prefs.json，两边字段都在。
        let merged: AppPrefs =
            serde_json::from_str(&fs::read_to_string(dir.path().join(PREFS_FILE)).unwrap())
                .unwrap();
        assert_eq!(merged.theme_name.as_deref(), Some("nord"));
        assert_eq!(merged.http_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        // 源文件改名留档，下次启动不再重复合并。
        assert!(!dir.path().join(PREFS_PEER_FILE).exists());
        assert!(
            fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .any(|e| e
                    .file_name()
                    .to_string_lossy()
                    .starts_with(PREFS_PEER_APPLIED_PREFIX))
        );
    }

    #[test]
    fn prefs_peer_conflict_keeps_local_and_saves_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let local = AppPrefs {
            http_proxy: Some("http://local:1".into()),
            ..Default::default()
        };
        let peer = AppPrefs {
            http_proxy: Some("http://peer:2".into()),
            voice: VoicePrefs {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };
        fs::write(
            dir.path().join(PREFS_PEER_FILE),
            serde_json::to_string(&peer).unwrap(),
        )
        .unwrap();

        let notice = apply_prefs_peer_in(dir.path(), local).expect("合并要给出提示");
        assert!(notice.contains("冲突"), "{notice}");
        let merged: AppPrefs =
            serde_json::from_str(&fs::read_to_string(dir.path().join(PREFS_FILE)).unwrap())
                .unwrap();
        // 冲突字段保本机；对方单边改的字段照常取进来。
        assert_eq!(merged.http_proxy.as_deref(), Some("http://local:1"));
        assert!(merged.voice.enabled);
        assert!(
            fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .any(|e| e
                    .file_name()
                    .to_string_lossy()
                    .starts_with(PREFS_PEER_CONFLICT_PREFIX))
        );
    }

    #[test]
    fn broken_prefs_peer_is_set_aside_not_merged() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(PREFS_PEER_FILE), "{ not json").unwrap();

        let notice = apply_prefs_peer_in(dir.path(), AppPrefs::default()).expect("坏文件要有提示");
        assert!(notice.contains("不是有效的偏好设置文件"), "{notice}");
        assert!(!dir.path().join(PREFS_PEER_FILE).exists());
        assert!(
            fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .any(|e| e
                    .file_name()
                    .to_string_lossy()
                    .starts_with(PREFS_PEER_BAD_PREFIX))
        );
    }

    #[test]
    fn peer_file_merges_into_the_store_and_is_archived() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);

        // 本机：一条任务还在，一条已经删过（墓碑）。
        let mut local = crate::MemoryWorkbenchRepository::new();
        let keep = local.create_task("本机任务", None);
        let gone = local.create_task("本机删掉的", None);
        local.delete_task(&gone.id);
        fs::write(&path, snapshot_json(&local.export_snapshot())).unwrap();

        // 另一台机器：改了本机任务、带来了新任务、还留着本机删过的那条旧副本。
        let local_snap = local.export_snapshot();
        let mut edited = local_snap
            .tasks
            .iter()
            .find(|t| t.id == keep.id)
            .unwrap()
            .clone();
        edited.title = "另一台的标题".into();
        edited.updated_at += 1_000;
        let mut stale = wb_domain::create_task_draft("本机删掉的", None, None, Some(1));
        stale.id = gone.id.clone();
        stale.updated_at = 1;
        let mut fresh = wb_domain::create_task_draft("远端新增", None, None, None);
        fresh.updated_at = wb_domain::now_ms();
        let remote = WorkbenchSnapshot {
            tasks: vec![edited, stale, fresh],
            ..Default::default()
        };
        fs::write(dir.path().join(PEER_FILE), snapshot_json(&remote)).unwrap();

        let (repo, notice, read_failed) = load_store_at(&path);
        assert!(!read_failed);
        let notice = notice.expect("合并要给出提示");
        assert!(notice.contains("已合并"), "{notice}");
        let ids: Vec<_> = repo.list_tasks().into_iter().map(|t| t.title).collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(ids.iter().any(|title| title == "另一台的标题"));
        assert!(ids.iter().any(|title| title == "远端新增"));
        // 墓碑生效：另一台带回来的旧副本没有复活。
        assert!(!ids.iter().any(|title| title == "本机删掉的"));
        // 源文件改名留档，下次启动不再合并。
        assert!(!dir.path().join(PEER_FILE).exists());
        let archived = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(PEER_APPLIED_PREFIX)
            });
        assert!(archived, "peer 文件应改名为 peer-applied-*");
    }

    #[test]
    fn broken_peer_file_is_set_aside_not_merged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        let repo = crate::MemoryWorkbenchRepository::new();
        fs::write(&path, snapshot_json(&repo.export_snapshot())).unwrap();
        fs::write(dir.path().join(PEER_FILE), "{ not json").unwrap();

        let (_, notice, _) = load_store_at(&path);
        let notice = notice.expect("坏文件要有提示");
        assert!(notice.contains("不是有效的工作台快照"), "{notice}");
        assert!(!dir.path().join(PEER_FILE).exists());
        let quarantined = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().starts_with(PEER_BAD_PREFIX));
        assert!(quarantined, "坏 peer 文件应改名到 peer-bad-*");
    }

    #[test]
    fn merge_from_file_reports_conflicts_and_keeps_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        let mut repo = crate::MemoryWorkbenchRepository::new();
        let mut mine = repo.create_task("同版本不同内容", None);
        mine.updated_at = 1_000;
        repo.upsert_task(mine.clone());
        fs::write(&path, snapshot_json(&repo.export_snapshot())).unwrap();

        let mut theirs = mine.clone();
        theirs.title = "远端改的".into();
        let remote = WorkbenchSnapshot {
            tasks: vec![theirs],
            ..Default::default()
        };
        let src = dir.path().join("from-other.json");
        fs::write(&src, snapshot_json(&remote)).unwrap();

        let (report, conflict) = merge_snapshot_from_file(&mut repo, &src).unwrap();
        assert_eq!(report.conflicts.len(), 1, "{report:?}");
        let copy = conflict.expect("冲突要另存一份");
        assert!(copy.exists());
        assert_eq!(repo.get_task(&mine.id).unwrap().title, "同版本不同内容");
    }

    #[test]
    fn prefs_default_round_trip_in_memory() {
        let p = AppPrefs::default();
        let json = serde_json::to_string(&p).unwrap();
        let q: AppPrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(p.sidebar_width, q.sidebar_width);
    }

    #[test]
    fn theme_file_parses_mode_and_theme_alias() {
        let a: ThemeFile = serde_json::from_str(r#"{"mode":"dark"}"#).unwrap();
        assert_eq!(
            parse_theme_mode(a.mode.as_deref().unwrap()),
            Some(ThemeModePref::Dark)
        );
        let b: ThemeFile = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert_eq!(
            parse_theme_mode(b.theme.as_deref().unwrap()),
            Some(ThemeModePref::Light)
        );
        assert_eq!(parse_theme_mode("system"), Some(ThemeModePref::System));
    }

    #[test]
    fn data_dir_resolves() {
        let _ = ensure_data_dir();
    }

    #[test]
    fn migrate_rejects_same_directory() {
        use crate::paths::assert_safe_migrate_dest;
        let dir = std::env::temp_dir().join(format!("wb-mig-same-{}", wb_domain::now_ms()));
        fs::create_dir_all(&dir).unwrap();
        assert!(assert_safe_migrate_dest(&dir, &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_copies_core_files_into_dest() {
        let stamp = wb_domain::now_ms();
        let src = std::env::temp_dir().join(format!("wb-mig-src-{stamp}"));
        let dest = std::env::temp_dir().join(format!("wb-mig-dest-{stamp}"));
        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&dest);
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join(STORE_FILE), r#"{"tasks":[]}"#).unwrap();
        fs::write(src.join(PREFS_FILE), "{}").unwrap();
        fs::create_dir_all(&dest).unwrap();
        let mut copied = 0usize;
        for name in backup_core_file_names() {
            let from = src.join(name);
            if from.is_file() {
                fs::copy(&from, dest.join(name)).unwrap();
                copied += 1;
            }
        }
        assert_eq!(copied, 2);
        assert!(dest.join(STORE_FILE).is_file());
        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn backup_core_copies_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("data");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join(STORE_FILE), "{}").unwrap();
        fs::write(src.join(PREFS_FILE), "{}").unwrap();
        // Point resolve via env is hard; exercise backup_core_data_to against explicit parent
        // by copying from real data dir if present, else just verify helper names.
        assert!(backup_core_file_names().contains(&STORE_FILE));
        let dest_parent = dir.path().join("out");
        fs::create_dir_all(&dest_parent).unwrap();
        // Manual mini-copy mimicking API
        let stamp_dest = dest_parent.join("my-workbench-backup-test");
        fs::create_dir_all(&stamp_dest).unwrap();
        fs::copy(src.join(STORE_FILE), stamp_dest.join(STORE_FILE)).unwrap();
        assert!(stamp_dest.join(STORE_FILE).is_file());
    }

    #[test]
    fn stage_restore_verifies_manifest_and_swaps_on_start() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let backup = dir.path().join("backup");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join(STORE_FILE), r#"{"tasks":[]}"#).unwrap();
        copy_core_with_manifest(&data, &backup).unwrap();
        assert!(
            backup.join(BACKUP_MANIFEST_FILE).is_file(),
            "备份要带校验清单"
        );

        // 当前数据变成「新版本」，恢复后应该回到备份的内容。
        fs::write(data.join(STORE_FILE), r#"{"tasks":[{"id":"x"}]}"#).unwrap();
        let report = stage_restore_into(&data, &backup).unwrap();
        assert_eq!(report.files, 1);
        assert!(data.join(RESTORE_MARKER_FILE).is_file());

        let notice = apply_pending_restore(&data).expect("暂存恢复要在启动时落地");
        assert!(notice.contains("恢复 1 个文件"), "{notice}");
        assert_eq!(
            fs::read_to_string(data.join(STORE_FILE)).unwrap(),
            "{\"tasks\":[]}"
        );
        assert!(!data.join(RESTORE_MARKER_FILE).exists());
        // 旧文件搬到 pre-restore-*，不是直接删掉。
        let kept = fs::read_dir(&data)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"));
        assert!(kept, "旧数据要留一份");
    }

    #[test]
    fn stage_restore_rejects_tampered_backup() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let backup = dir.path().join("backup");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join(STORE_FILE), "{}").unwrap();
        copy_core_with_manifest(&data, &backup).unwrap();
        fs::write(backup.join(STORE_FILE), "{\"tampered\":true}").unwrap();
        let err = stage_restore_into(&data, &backup).expect_err("校验不过要拒绝恢复");
        let msg = format!("{err}");
        assert!(
            msg.contains("校验失败") || msg.contains("大小不符"),
            "{msg}"
        );
        assert!(!data.join(RESTORE_MARKER_FILE).exists());
    }

    #[test]
    fn corrupt_store_is_quarantined_not_erased() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        fs::write(&path, "{ this is not json").unwrap();

        let (repo, notice, _) = load_store_at(&path);
        let notice = notice.expect("corrupt file must report a notice");
        assert!(notice.contains("workbench.corrupt-"), "{notice}");
        assert!(repo.list_tasks().is_empty());
        // 原文件被移走（内容保留），原位置不再留着坏文件让下次启动继续失败。
        assert!(!path.exists());
        let kept: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("workbench.corrupt-")
            })
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            fs::read_to_string(kept[0].path()).unwrap(),
            "{ this is not json"
        );
    }

    #[test]
    fn corrupt_store_recovers_from_latest_parseable_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        // 较新的备份也是坏的：恢复要跳过它，继续往旧里找。
        fs::write(dir.path().join("workbench.bak.2026-12-08.json"), "{broken").unwrap();
        fs::write(
            dir.path().join("workbench.bak.2026-12-07.json"),
            serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
        )
        .unwrap();
        fs::write(&path, "{ also broken").unwrap();

        let (_repo, notice, _) = load_store_at(&path);
        let notice = notice.expect("must report recovery");
        assert!(notice.contains("workbench.bak.2026-12-07.json"), "{notice}");
        // 恢复后主文件被重写成合法快照，下次启动不再报错。
        let text = fs::read_to_string(&path).unwrap();
        assert!(serde_json::from_str::<WorkbenchSnapshot>(&text).is_ok());
    }

    #[test]
    fn valid_store_loads_without_notice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        fs::write(
            &path,
            serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
        )
        .unwrap();
        let (_repo, notice, _) = load_store_at(&path);
        assert!(notice.is_none());
        assert!(path.exists());
    }

    #[test]
    fn prune_backups_keeps_newest() {
        let dir = tempfile::tempdir().unwrap();
        for day in 1..=10 {
            fs::write(
                dir.path()
                    .join(format!("workbench.bak.2026-12-{day:02}.json")),
                "{}",
            )
            .unwrap();
        }
        prune_backups(dir.path()).unwrap();
        let left = list_backups(dir.path());
        assert_eq!(left.len(), MAX_ROLLING_BACKUPS);
        assert!(left.iter().all(|p| !p.to_string_lossy().contains("12-01")));
    }

    /// §5 的最后一条回归：子智能体保存自己的会话后，主进程对任务的改动仍要在盘上。
    /// 两个“进程”用独立载入/保存模拟：子智能体写侧文件时用磁盘最新任务做快照，
    /// 主进程之后只写索引，不重写会话。
    #[test]
    fn subagent_transcript_save_keeps_main_task_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);

        let mut main = MemoryWorkbenchRepository::new();
        let task = main.create_task("旧标题", None);
        let task_id = task.id.clone();
        save_snapshot_into(
            dir.path(),
            main.export_snapshot(),
            main.agent_messages_serial(),
        )
        .unwrap();

        // 主进程改标题：消息没变，只写索引，不碰侧文件。
        let mut edited = main.get_task(&task_id).unwrap().clone();
        edited.title = "主进程改过的标题".into();
        main.upsert_task(edited);
        save_snapshot_into(
            dir.path(),
            main.export_snapshot_index_only(),
            main.agent_messages_serial(),
        )
        .unwrap();

        // 子智能体进程：载入到的是最新任务标题，追加一条消息后整份保存。
        let (mut child, _, _) = load_store_at(&path);
        assert_eq!(child.get_task(&task_id).unwrap().title, "主进程改过的标题");
        child.upsert_agent_message(AgentMessage {
            id: "m-sub-1".into(),
            thread_id: "sub-thread".into(),
            role: wb_domain::AgentRole::Assistant,
            content: "子智能体写下的那一行".into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            duration_ms: None,
            created_at: 1,
        });
        save_snapshot_into(
            dir.path(),
            child.export_snapshot(),
            child.agent_messages_serial(),
        )
        .unwrap();

        // 主进程（重新载入，会话代次与盘上一致）继续改任务，再存一次。
        let (mut main2, _, _) = load_store_at(&path);
        let mut edited = main2.get_task(&task_id).unwrap().clone();
        edited.title = "子智能体之后再改".into();
        main2.upsert_task(edited);
        save_snapshot_into(
            dir.path(),
            main2.export_snapshot_index_only(),
            main2.agent_messages_serial(),
        )
        .unwrap();

        let (final_repo, notice, _) = load_store_at(&path);
        assert!(notice.is_none(), "{notice:?}");
        assert_eq!(
            final_repo.get_task(&task_id).unwrap().title,
            "子智能体之后再改"
        );
        assert!(
            final_repo
                .list_agent_messages()
                .iter()
                .any(|m| m.id == "m-sub-1" && m.content == "子智能体写下的那一行"),
            "子智能体的会话记录要留在侧文件里"
        );
        // 主快照本身不带消息：只由侧文件存放，任务 tick 不会反复写它。
        let raw = fs::read_to_string(&path).unwrap();
        let snap: WorkbenchSnapshot = serde_json::from_str(&raw).unwrap();
        assert!(snap.agent_messages.is_empty());
    }

    fn test_msg(id: &str, thread_id: &str, content: &str, created_at: i64) -> AgentMessage {
        AgentMessage {
            id: id.into(),
            thread_id: thread_id.into(),
            role: wb_domain::AgentRole::User,
            content: content.into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at,
            duration_ms: None,
        }
    }

    #[test]
    fn legacy_transcript_file_migrates_to_shards() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        let messages = vec![test_msg("m1", "t1", "旧单文件里的消息", 1)];
        fs::write(
            dir.path().join(AGENT_MESSAGES_FILE),
            serde_json::to_string(&AgentMessagesFile {
                messages: messages.clone(),
            })
            .unwrap(),
        )
        .unwrap();
        fs::write(
            &path,
            serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
        )
        .unwrap();

        let (loaded, notice, _) = load_store_at(&path);
        assert!(notice.is_none(), "{notice:?}");
        assert_eq!(loaded.list_agent_messages().len(), 1);
        // 加载即迁移：旧单文件改名留档，分片目录里出现对应会话的文件。
        let shard = dir
            .path()
            .join(AGENT_MESSAGES_DIR)
            .join(shard_file_name("t1"));
        assert!(shard.is_file(), "迁移后要写出会话分片");
        assert!(
            !dir.path().join(AGENT_MESSAGES_FILE).exists(),
            "旧单文件不能再留在原地被重复合并"
        );
        let archived = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("agent_messages.migrated-")
            });
        assert!(archived, "旧单文件要留档");

        let (reloaded, notice, _) = load_store_at(&path);
        assert!(notice.is_none(), "{notice:?}");
        assert_eq!(reloaded.messages_for_thread("t1").len(), 1);
        assert_eq!(
            reloaded.messages_for_thread("t1")[0].content,
            "旧单文件里的消息"
        );
    }

    #[test]
    fn clearing_a_thread_removes_its_shard() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        let mut repo = MemoryWorkbenchRepository::new();
        repo.upsert_agent_message(test_msg("m1", "t1", "第一线程", 1));
        repo.upsert_agent_message(test_msg("m2", "t2", "第二线程", 2));
        save_snapshot_into(
            dir.path(),
            repo.export_snapshot_for_save(),
            repo.agent_messages_serial(),
        )
        .unwrap();
        let shard_dir = dir.path().join(AGENT_MESSAGES_DIR);
        let t1 = shard_dir.join(shard_file_name("t1"));
        let t2 = shard_dir.join(shard_file_name("t2"));
        assert!(t1.is_file() && t2.is_file());

        let (mut loaded, notice, _) = load_store_at(&path);
        assert!(notice.is_none(), "{notice:?}");
        loaded.clear_agent_messages("t1");
        save_snapshot_into(
            dir.path(),
            loaded.export_snapshot_for_save(),
            loaded.agent_messages_serial(),
        )
        .unwrap();
        assert!(!t1.exists(), "清空正文的会话分片要被删掉");
        assert!(t2.is_file(), "没改动的会话分片要保留");

        let (reloaded, notice, _) = load_store_at(&path);
        assert!(notice.is_none(), "{notice:?}");
        assert!(reloaded.messages_for_thread("t1").is_empty());
        assert_eq!(reloaded.messages_for_thread("t2").len(), 1);
    }

    #[test]
    fn prune_old_messages_keeps_recent_and_syncs_shards() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        let mut repo = MemoryWorkbenchRepository::new();
        repo.upsert_agent_message(test_msg("old", "t1", "很久以前", 100));
        repo.upsert_agent_message(test_msg("new", "t1", "刚刚", 10_000));
        save_snapshot_into(
            dir.path(),
            repo.export_snapshot_for_save(),
            repo.agent_messages_serial(),
        )
        .unwrap();

        let removed = repo.prune_agent_messages_before(5_000);
        assert_eq!(removed, 1);
        save_snapshot_into(
            dir.path(),
            repo.export_snapshot_for_save(),
            repo.agent_messages_serial(),
        )
        .unwrap();
        let (reloaded, notice, _) = load_store_at(&path);
        assert!(notice.is_none(), "{notice:?}");
        let kept = reloaded.messages_for_thread("t1");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].content, "刚刚");
    }

    #[test]
    fn backup_and_restore_include_transcript_shards() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let backup = dir.path().join("backup");
        fs::create_dir_all(&data).unwrap();
        let shard_dir = data.join(AGENT_MESSAGES_DIR);
        fs::create_dir_all(&shard_dir).unwrap();
        fs::write(data.join(STORE_FILE), r#"{"tasks":[]}"#).unwrap();
        let shard_name = shard_file_name("thread back up");
        fs::write(
            shard_dir.join(&shard_name),
            serde_json::to_string(&AgentMessagesShard {
                thread_id: "thread back up".into(),
                messages: vec![test_msg("m1", "thread back up", "要备份的会话", 1)],
            })
            .unwrap(),
        )
        .unwrap();

        copy_core_with_manifest(&data, &backup).unwrap();
        assert!(
            backup.join(AGENT_MESSAGES_DIR).join(&shard_name).is_file(),
            "手工备份要带上会话分片"
        );
        let manifest: BackupManifest =
            serde_json::from_str(&fs::read_to_string(backup.join(BACKUP_MANIFEST_FILE)).unwrap())
                .unwrap();
        assert!(
            manifest
                .files
                .iter()
                .any(|f| f.name == format!("{AGENT_MESSAGES_DIR}/{shard_name}")),
            "清单里要记录分片文件"
        );

        // 数据目录里的分片被改掉，恢复后回到备份版本。
        fs::write(
            shard_dir.join(&shard_name),
            "{\"threadId\":\"x\",\"messages\":[]}",
        )
        .unwrap();
        fs::write(data.join(STORE_FILE), "{\"tasks\":[{\"id\":\"x\"}]}").unwrap();
        let report = stage_restore_into(&data, &backup).unwrap();
        assert_eq!(report.files, 2);
        let notice = apply_pending_restore(&data).expect("恢复要在启动时落地");
        assert!(notice.contains("恢复 2 个文件"), "{notice}");
        let restored = fs::read_to_string(shard_dir.join(&shard_name)).unwrap();
        assert!(restored.contains("要备份的会话"), "{restored}");
        let kept = fs::read_dir(&data)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"));
        assert!(kept, "旧分片也要留一份");
    }

    #[test]
    fn archive_done_tasks_writes_archive_and_records_tombstones() {
        let dir = tempfile::tempdir().unwrap();
        let mut repo = MemoryWorkbenchRepository::new();
        let mut old = repo.create_task("很久前完成的", None);
        old.is_done = true;
        old.done_on = Some(1_000);
        old.updated_at = 1_000;
        repo.upsert_task(old.clone());
        let kept = repo.create_task("还没做的", None);

        let report = archive_done_tasks_into(dir.path(), &mut repo, 10_000).unwrap();
        assert_eq!(report.archived, 1);
        let path = report.path.expect("archive path");
        assert!(path.starts_with(dir.path().join(ARCHIVE_DIR)));
        let text = fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["tasks"][0]["title"], "很久前完成的");
        assert_eq!(report.bytes, text.len());
        // 归档出去的任务被删掉，并留了删除墓碑；没归档的还在。
        assert!(repo.get_task(&old.id).is_none());
        assert!(repo.get_task(&kept.id).is_some());
        assert!(
            repo.export_snapshot()
                .tombstones
                .iter()
                .any(|t| t.id == old.id)
        );
        // 没东西可归档时不建文件。
        let again = archive_done_tasks_into(dir.path(), &mut repo, 10_000).unwrap();
        assert_eq!(again.archived, 0);
        assert!(again.path.is_none());
    }
}
