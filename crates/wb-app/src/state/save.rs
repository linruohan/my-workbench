//! 后台快照写入。突发编辑只保留最新一份。

use super::AppState;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use wb_domain::now_ms;
use wb_store::{SaveStatus, WorkbenchSnapshot, messages_serial_on_disk, save_snapshot, save_store};

/// One queued save. Only the newest snapshot matters, so a burst of edits
/// replaces the pending job instead of spawning a thread per mutation.
/// `messages_serial` travels with the snapshot so the writer knows whether
/// `agent_messages.json` has to be rewritten too.
struct SaveJob {
    snapshot: WorkbenchSnapshot,
    messages_serial: u64,
    generation: u64,
    state: AppState,
}

fn save_slot() -> &'static Mutex<Option<SaveJob>> {
    static SLOT: OnceLock<Mutex<Option<SaveJob>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn save_signal() -> &'static Condvar {
    static SIGNAL: OnceLock<Condvar> = OnceLock::new();
    SIGNAL.get_or_init(Condvar::new)
}

fn save_write_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn save_latest() -> &'static AtomicU64 {
    static LATEST: AtomicU64 = AtomicU64::new(0);
    &LATEST
}

/// Start the single background writer on first use. Waking one long-lived
/// thread beats spawning a thread (and cloning the snapshot into it) on every
/// mutation.
fn ensure_save_writer() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let spawned = std::thread::Builder::new()
            .name("wb-save".into())
            .spawn(|| {
                loop {
                    let job = {
                        let mut slot = save_slot().lock().unwrap_or_else(|e| e.into_inner());
                        while slot.is_none() {
                            slot = save_signal().wait(slot).unwrap_or_else(|e| e.into_inner());
                        }
                        slot.take()
                    };
                    if let Some(job) = job {
                        // 输入爆发时把几次改动合成一次写盘：等一小段再确认
                        // 没有更新的快照（槽里只留最新的那份）。
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        write_snapshot(job);
                    }
                }
            });
        if let Err(e) = spawned {
            log::warn!("无法启动后台保存线程: {e}");
        }
    });
}

impl AppState {
    /// Export under the state lock, then serialize and write on a background thread.
    /// A newer export supersedes an older in-flight write.
    pub fn persist_if_dirty(&self) -> bool {
        let absorbed = self.absorb_disk_writes();
        let Some((snapshot, messages_serial)) = self.take_dirty_snapshot() else {
            return absorbed;
        };
        ensure_save_writer();
        let generation = save_latest().fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut slot = save_slot().lock().unwrap_or_else(|e| e.into_inner());
            // Keep only the newest snapshot: older queued jobs are dropped unwritten.
            *slot = Some(SaveJob {
                snapshot,
                messages_serial,
                generation,
                state: self.clone(),
            });
        }
        save_signal().notify_one();
        absorbed
    }

    /// 同步写完所有数据并退出。用于关窗 / 应用退出前。
    pub fn persist_blocking(&self) {
        // 丢弃排队中的后台任务：它持有的是 repo 某个时刻的只读快照，
        // 写内存中的最新状态可以完整覆盖它。
        {
            let mut slot = save_slot().lock().unwrap_or_else(|e| e.into_inner());
            slot.take();
        }
        // 让已在执行的后台写入失效，避免它用旧快照盖掉这次同步写入。
        save_latest().fetch_add(1, Ordering::SeqCst);
        let _guard = save_write_lock().lock().unwrap_or_else(|e| e.into_inner());
        // 必须无条件写一次：后台导出快照时会清掉 dirty 标记，此时 repo
        // 看起来不脏，但那份快照可能还没落盘（或被上面丢弃）。
        self.absorb_disk_writes();
        self.with_mut(|s| match save_store(&mut s.repo) {
            Ok(status) => s.save_status = status,
            Err(e) => {
                log::warn!("退出保存失败: {e}");
                s.save_status = SaveStatus {
                    ok: false,
                    message: Some(e.to_string()),
                    at: now_ms(),
                    bytes: None,
                    warning: None,
                };
            }
        });
    }

    fn take_dirty_snapshot(&self) -> Option<(WorkbenchSnapshot, u64)> {
        self.with_mut(|s| {
            if !s.repo.is_dirty() {
                return None;
            }
            let messages_serial = s.repo.agent_messages_serial();
            // 会话侧文件已是最新时，导出连消息体一起克隆毫无意义。
            let snap = if messages_serial == messages_serial_on_disk() {
                s.repo.export_snapshot_index_only()
            } else {
                s.repo.export_snapshot_for_save()
            };
            s.repo.clear_dirty();
            Some((snap, messages_serial))
        })
    }
}

fn write_snapshot(job: SaveJob) {
    let SaveJob {
        snapshot,
        messages_serial,
        generation,
        state,
    } = job;
    let _guard = save_write_lock().lock().unwrap_or_else(|e| e.into_inner());
    if save_latest().load(Ordering::SeqCst) != generation {
        return;
    }
    match save_snapshot(snapshot, messages_serial) {
        Ok(status) => state.with_mut(|s| s.save_status = status),
        Err(e) => {
            log::warn!("保存快照失败: {e}");
            state.with_mut(|s| {
                s.repo.mark_dirty();
                s.save_status = SaveStatus {
                    ok: false,
                    message: Some(e.to_string()),
                    at: now_ms(),
                    bytes: None,
                    warning: None,
                };
            });
        }
    }
}
