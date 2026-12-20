//! 写入会话分片与每日备份。

use super::*;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use wb_domain::AgentMessage;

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
pub(in crate::persist) fn write_transcripts(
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
