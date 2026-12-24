use std::sync::{Arc, Mutex};
use wb_domain::{AppPrefs, ThemeModePref, format_local_day};
use wb_store::{
    MemoryWorkbenchRepository, SaveStatus, load_prefs, load_store_for_merge,
    merge_loaded_disk_into_repo, now_ms, save_prefs,
};

/// 界面改仓库时合并结果作废，重试几次后再退回持锁合并。
const ABSORB_RETRY: usize = 8;
/// 写偏好期间界面又改了内存值时，按最新一份重写。
const PREFS_WRITE_RETRY: usize = 8;

/// Crash recovery only counts a short slice. A later relaunch must not add the
/// hours the app was closed onto a running timer.
const TIMER_RECOVER_CAP_MS: i64 = 20_000;

mod load;
mod nav;
mod save;

pub use nav::AppNav;
pub(crate) use save::{persist_in_background, persist_prefs_in_background};

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Mutex<AppStateInner>>,
}

pub struct AppStateInner {
    pub repo: MemoryWorkbenchRepository,
    pub prefs: AppPrefs,
    pub nav: AppNav,
    /// View to restore when leaving Settings.
    pub nav_before_settings: AppNav,
    pub active_project_id: Option<String>,
    pub active_tag_id: Option<String>,
    pub save_status: SaveStatus,
    pub palette_open: bool,
    pub notifications_open: bool,
    pub selected_task_id: Option<String>,
    pub kb_current_file: Option<String>,
    /// Query to select in the knowledge editor after the palette opens a file.
    pub kb_pending_query: Option<String>,
    pub last_tick: i64,
    /// Active timer: (task_id, started_at_ms)
    pub active_timer: Option<(String, i64)>,
    /// 与 `prefs.session.timer_revision` 对齐；工具改跑表后界面按更大的值吸收。
    pub timer_revision: u64,
    /// 当前 Hadron 工作区根目录。定时投递写进这个工作区的会话 field。
    pub hadron_workspace_root: Option<String>,
    /// 当前 Hadron 工作区在宿主列表中的下标。
    pub hadron_workspace_index: Option<usize>,
    /// 当前前台 Hadron 会话 id。`active` 表示工作区默认会话。
    pub hadron_session_id: Option<String>,
    /// 定时投递成功后，下一拍把这个会话切到前台。
    pub pending_hadron_focus: Option<(usize, String)>,
}

impl AppState {
    pub fn with<R>(&self, f: impl FnOnce(&AppStateInner) -> R) -> R {
        // 中毒也继续用：数据还在，只是之前某个回调 panic 过。直接 unwrap 会
        // 让此后每一次读写都 panic，整个应用卡死在一个已经坏掉的锁上。
        f(&self.inner.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn with_mut<R>(&self, f: impl FnOnce(&mut AppStateInner) -> R) -> R {
        f(&mut self.inner.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// 把磁盘上后台写入（子智能体等）合并进内存仓库。有变化时返回 `true`。
    /// 合并失败会写进 `save_status`，标题栏据此提示，避免界面继续显示「已保存」。
    pub fn absorb_disk_writes(&self) -> bool {
        self.try_absorb_disk_writes().unwrap_or(false)
    }

    /// 与 [`Self::absorb_disk_writes`] 相同，但把失败交给调用方，避免随后用内存旧副本盖盘。
    ///
    /// 等文件锁和读 `workbench.json` 都不占界面状态锁；合并期间如果界面改了仓库，
    /// 丢掉这份结果再试，避免用过期内存副本盖掉刚写下的行。
    pub fn try_absorb_disk_writes(&self) -> Result<bool, ()> {
        let disk = match load_store_for_merge() {
            Ok(disk) => disk,
            Err(err) => {
                log::warn!("合并磁盘快照失败: {err:#}");
                self.with_mut(|s| {
                    s.save_status = SaveStatus {
                        ok: false,
                        message: Some(format!("合并磁盘快照失败：{err:#}")),
                        at: now_ms(),
                        bytes: None,
                        warning: None,
                    };
                });
                return Err(());
            }
        };
        let disk_snapshot = disk.export_snapshot();
        let disk_ids: std::collections::HashSet<String> = disk
            .list_agent_messages()
            .into_iter()
            .map(|message| message.id)
            .collect();
        for _ in 0..ABSORB_RETRY {
            let (revision, mut staged, was_dirty, messages_were_dirty) = self.with(|s| {
                (
                    s.repo.data_revision(),
                    s.repo.export_snapshot(),
                    s.repo.is_dirty(),
                    s.repo.agent_messages_serial() != wb_store::messages_serial_on_disk(),
                )
            });
            let before_ids: std::collections::HashSet<String> = staged
                .agent_messages
                .iter()
                .map(|message| message.id.clone())
                .collect();
            let report = wb_store::merge_snapshot(&mut staged, disk_snapshot.clone());
            let changed =
                report.added + report.updated + report.removed > 0 || !report.conflicts.is_empty();
            let applied = self.with_mut(|s| {
                if s.repo.data_revision() != revision {
                    return None;
                }
                if changed {
                    let memory_has_unwritten = before_ids.iter().any(|id| !disk_ids.contains(id));
                    s.repo.import_snapshot(staged);
                    if messages_were_dirty || memory_has_unwritten {
                        s.repo.mark_agent_messages_dirty();
                    }
                    if was_dirty || messages_were_dirty || memory_has_unwritten {
                        s.repo.mark_dirty();
                    }
                }
                clear_absorb_failure(&mut s.save_status);
                Some(changed)
            });
            if let Some(changed) = applied {
                return Ok(changed);
            }
        }
        let changed = self.with_mut(|s| {
            let changed = merge_loaded_disk_into_repo(&mut s.repo, &disk);
            clear_absorb_failure(&mut s.save_status);
            changed
        });
        Ok(changed)
    }

    /// Shell id from General settings. Empty and `auto` follow the host default.
    #[allow(dead_code)]
    pub fn terminal_program(&self) -> String {
        self.with(|s| s.prefs.general.terminal_shell.clone())
    }

    /// 把语音引擎、语言、录音设备和 HTTP 代理交给宿主。宿主自己不读 `prefs.json`。
    pub fn sync_host_runtime_prefs(&self) {
        self.with(|s| apply_host_runtime_prefs(&s.prefs));
    }

    /// 排队把当前内存偏好写到磁盘。界面路径走这里，真正的文件锁在后台线程上等。
    pub fn persist_prefs(&self) {
        self.sync_host_runtime_prefs();
        persist_prefs_in_background(self);
    }

    /// 退出前同步写完偏好。会丢掉尚未落盘的后台排队任务，改写内存里的最新值。
    pub fn persist_prefs_blocking(&self) {
        save::take_queued_prefs();
        save::invalidate_prefs_writes();
        let _guard = save::lock_prefs_writes();
        self.persist_prefs_now();
    }

    pub(super) fn persist_prefs_now(&self) {
        self.absorb_timer_from_prefs();
        self.sync_host_runtime_prefs();
        for _ in 0..PREFS_WRITE_RETRY {
            let prefs = self.with(|s| s.prefs.clone());
            if let Err(e) = save_prefs(&prefs) {
                log::warn!("保存 prefs 失败: {e}");
                return;
            }
            if self.with(|s| s.prefs == prefs) {
                return;
            }
        }
        let prefs = self.with(|s| s.prefs.clone());
        if let Err(e) = save_prefs(&prefs) {
            log::warn!("保存 prefs 失败: {e}");
        }
    }

    /// 工具进程改过跑表时，把磁盘上更新的计时吸收进界面。
    pub fn absorb_timer_from_prefs(&self) -> bool {
        let Ok(prefs) = load_prefs() else {
            return false;
        };
        self.with_mut(|s| {
            if prefs.session.timer_revision <= s.timer_revision {
                return false;
            }
            s.timer_revision = prefs.session.timer_revision;
            s.active_timer = match (
                prefs.session.timer_task_id.clone(),
                prefs.session.timer_started_at,
            ) {
                (Some(id), Some(started)) if s.repo.get_task(&id).is_some() => Some((id, started)),
                _ => None,
            };
            s.prefs.session.timer_task_id = s.active_timer.as_ref().map(|(id, _)| id.clone());
            s.prefs.session.timer_started_at = s.active_timer.as_ref().map(|(_, started)| *started);
            s.prefs.session.timer_revision = s.timer_revision;
            true
        })
    }

    /// Write the open page, task, and running timer into `prefs.json`.
    pub fn remember_session(&self) {
        let changed = self.with_mut(|s| {
            let next = wb_domain::UiSession {
                nav: Some(s.nav.id().into()),
                thread_id: None,
                task_id: s.selected_task_id.clone(),
                project_id: s.active_project_id.clone(),
                tag_id: s.active_tag_id.clone(),
                timer_task_id: s.active_timer.as_ref().map(|(id, _)| id.clone()),
                timer_started_at: s.active_timer.as_ref().map(|(_, started)| *started),
                timer_revision: s.timer_revision,
            };
            if s.prefs.session == next {
                false
            } else {
                s.prefs.session = next;
                true
            }
        });
        if changed {
            self.persist_prefs();
        }
    }

    pub fn today(&self) -> String {
        format_local_day(now_ms())
    }

    pub fn theme_mode(&self) -> ThemeModePref {
        self.with(|s| s.prefs.theme_mode)
    }

    /// Push an in-app notification and optionally a desktop toast.
    pub fn push_notification(
        &self,
        kind: wb_domain::NotificationKind,
        title: &str,
        body: &str,
        related_id: Option<&str>,
    ) {
        let want_toast = self.with_mut(|s| {
            s.repo.push_notification(kind, title, body, related_id);
            s.prefs.system_notifications
        });
        if want_toast {
            if let Err(e) = wb_host::show_system_notification(title, body) {
                log::debug!("系统通知失败: {e}");
            }
        }
    }
}

fn clear_absorb_failure(status: &mut SaveStatus) {
    if !status.ok
        && status
            .message
            .as_deref()
            .is_some_and(|msg| msg.starts_with("合并磁盘快照失败"))
    {
        status.ok = true;
        status.message = None;
    }
}

fn apply_host_runtime_prefs(prefs: &AppPrefs) {
    wb_host::set_host_runtime_prefs(wb_host::HostRuntimePrefs {
        http_proxy: prefs.http_proxy.clone(),
        voice_engine: prefs.voice.engine.clone(),
        voice_language: prefs.voice.language.clone(),
        voice_input_device: prefs.voice.input_device.clone(),
    });
}
