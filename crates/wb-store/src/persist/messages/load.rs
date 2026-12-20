//! 读取旧单文件与会话分片。

use super::*;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub(in crate::persist) fn load_agent_messages(dir: &Path) -> AgentMessagesLoad {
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
pub(in crate::persist) fn shard_file_name(thread_id: &str) -> String {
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
