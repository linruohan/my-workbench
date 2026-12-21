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

pub(super) fn prefs_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Serializes whole-store read-modify-write from independent threads. The UI
/// thread's debounced writer and a background worker in the same process both
/// touch `workbench.json`; without this they can interleave and one snapshot
/// drops the other's edits. Cross-process exclusion is `workbench.lock`.
pub(super) fn store_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub const MAX_ROLLING_BACKUPS: usize = 7;

pub(super) const MAIN_BACKUP_PREFIX: &str = "workbench.bak.";
pub(super) const AGENT_BACKUP_PREFIX: &str = "agent_messages.bak.";
pub(super) const BACKUP_PREFIXES: [&str; 2] = [MAIN_BACKUP_PREFIX, AGENT_BACKUP_PREFIX];

/// Serial of the transcript contents the last successful write stored. Lets a
/// task tick skip re-serializing megabytes of chat history.
pub(super) static LAST_WRITTEN_MESSAGES_SERIAL: AtomicU64 = AtomicU64::new(0);

/// Serial currently on disk (0 before the first write in this process).
pub fn messages_serial_on_disk() -> u64 {
    LAST_WRITTEN_MESSAGES_SERIAL.load(Ordering::SeqCst)
}

pub(super) struct AgentMessagesLoad {
    pub(super) messages: Vec<AgentMessage>,
    pub(super) notice: Option<String>,
    /// Sidecar missing/corrupt in a way that the next save should heal.
    pub(super) needs_write: bool,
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

mod backup;
mod load;
mod lock;
mod messages;
mod peer;
mod prefs;
mod save;

pub use backup::*;
pub use load::*;
pub use peer::*;
pub use prefs::*;
pub use save::*;

pub(in crate::persist) use backup::{
    apply_pending_restore, list_backups, list_backups_for, maybe_daily_backup, prune_backups,
};
#[cfg(test)]
pub(in crate::persist) use backup::{copy_core_with_manifest, stage_restore_into};
pub(in crate::persist) use load::load_store_detailed_unlocked;
pub(in crate::persist) use load::{load_store_at, prune_corrupt_with_prefix};
#[cfg(test)]
pub(in crate::persist) use lock::StoreFileLock;
pub(in crate::persist) use lock::{acquire_prefs_io_lock, acquire_store_io_lock};
#[cfg(test)]
pub(in crate::persist) use messages::{AgentMessagesFile, AgentMessagesShard, shard_file_name};
pub(in crate::persist) use messages::{load_agent_messages, write_transcripts};
#[cfg(test)]
pub(in crate::persist) use peer::{PEER_APPLIED_PREFIX, PEER_BAD_PREFIX};
#[cfg(test)]
pub(in crate::persist) use prefs::{
    PREFS_PEER_APPLIED_PREFIX, PREFS_PEER_BAD_PREFIX, PREFS_PEER_CONFLICT_PREFIX, ThemeFile,
    parse_theme_mode,
};
#[cfg(test)]
pub(in crate::persist) use save::reconcile_snapshot_with_disk;
pub(crate) use save::save_snapshot_into;

pub(super) fn write_text_atomic(path: &Path, contents: &str) -> Result<()> {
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

#[cfg(test)]
mod tests;
