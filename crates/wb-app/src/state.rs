use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use wb_domain::{AppPrefs, ThemeModePref, format_local_day, now_ms, settle_timer_segment};
use wb_store::{
    MemoryWorkbenchRepository, SaveStatus, WorkbenchSnapshot, load_prefs, load_store_detailed,
    messages_serial_on_disk, save_prefs, save_snapshot, save_store,
};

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

/// Crash recovery only counts a short slice. A later relaunch must not add the
/// hours the app was closed onto a running timer.
const TIMER_RECOVER_CAP_MS: i64 = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppNav {
    Today,
    Inbox,
    Done,
    Planner,
    Timed,
    Projects,
    Tags,
    Knowledge,
    Agent,
    Settings,
}

impl AppNav {
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "今日",
            Self::Inbox => "收件箱",
            Self::Done => "已完成",
            Self::Planner => "计划",
            Self::Timed => "定时任务",
            Self::Projects => "项目",
            Self::Tags => "标签",
            Self::Knowledge => "知识库",
            Self::Agent => "Agent",
            Self::Settings => "设置",
        }
    }

    pub fn from_view_id(id: &str) -> Option<Self> {
        match id.trim().to_lowercase().as_str() {
            "today" => Some(Self::Today),
            "inbox" => Some(Self::Inbox),
            "done" => Some(Self::Done),
            "planner" => Some(Self::Planner),
            "timed" => Some(Self::Timed),
            "projects" => Some(Self::Projects),
            "tags" | "tag" => Some(Self::Tags),
            "knowledge" | "kb" => Some(Self::Knowledge),
            "agent" => Some(Self::Agent),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Inbox => "inbox",
            Self::Done => "done",
            Self::Planner => "planner",
            Self::Timed => "timed",
            Self::Projects => "projects",
            Self::Tags => "tags",
            Self::Knowledge => "knowledge",
            Self::Agent => "agent",
            Self::Settings => "settings",
        }
    }
}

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
    pub active_thread_id: Option<String>,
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
}

impl AppState {
    pub fn load() -> Self {
        // 暂存恢复包只在启动时落地：后台子智能体重读仓库时不能换文件。
        let restore_notice = wb_store::apply_pending_restore_on_startup();
        // 损坏的快照不再静默变成空库：load_store_detailed 会把坏文件另存到
        // workbench.corrupt-*.json，并尽量从滚动备份恢复。
        let (mut repo, load_notice, read_failed) = load_store_detailed();
        let load_notice = match (restore_notice, load_notice) {
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (a, b) => a.or(b),
        };
        if let Some(notice) = &load_notice {
            log::warn!("{notice}");
            // 提示写进通知中心：用户下次打开通知就能看到数据发生了什么。
            // 读不出来时以只读方式提示：别让这条提示把空库写回磁盘。
            repo.push_notification(
                wb_domain::NotificationKind::System,
                "数据恢复提示",
                notice,
                None,
            );
            if read_failed {
                repo.clear_dirty();
            }
        }
        // 另一台机器的偏好设置（prefs.peer.json）启动时逐字段合并，
        // 在读回 prefs 之前做，合并结果直接生效。
        if let Some(notice) = wb_store::apply_prefs_peer_on_startup() {
            log::info!("{notice}");
            repo.push_notification(
                wb_domain::NotificationKind::System,
                "偏好设置合并提示",
                &notice,
                None,
            );
        }
        let mut prefs = load_prefs().unwrap_or_default();
        let now = now_ms();
        let nav = prefs
            .session
            .nav
            .as_deref()
            .and_then(AppNav::from_view_id)
            .or_else(|| {
                AppNav::from_view_id(&prefs.general.startup_view).filter(|nav| {
                    !matches!(
                        nav,
                        AppNav::Settings | AppNav::Projects | AppNav::Tags | AppNav::Done
                    )
                })
            })
            .unwrap_or(AppNav::Today);
        let active_thread_id = prefs
            .session
            .thread_id
            .clone()
            .filter(|id| repo.get_agent_thread(id).is_some());
        let selected_task_id = prefs
            .session
            .task_id
            .clone()
            .filter(|id| repo.get_task(id).is_some());
        let active_project_id = prefs
            .session
            .project_id
            .clone()
            .filter(|id| repo.list_projects().iter().any(|project| &project.id == id));
        let active_tag_id = prefs
            .session
            .tag_id
            .clone()
            .filter(|id| repo.list_tags().iter().any(|tag| &tag.id == id));
        let mut prefs_dirty = false;
        let active_timer = match (
            prefs.session.timer_task_id.clone(),
            prefs.session.timer_started_at,
        ) {
            (Some(id), Some(started)) if repo.get_task(&id).is_some_and(|task| !task.is_done) => {
                let elapsed = now.saturating_sub(started);
                if (0..TIMER_RECOVER_CAP_MS).contains(&elapsed)
                    && let Some(mut task) = repo.get_task(&id).cloned()
                {
                    settle_timer_segment(&mut task, &format_local_day(now), elapsed, now);
                    repo.upsert_task(task);
                }
                prefs.session.timer_task_id = Some(id.clone());
                prefs.session.timer_started_at = Some(now);
                prefs_dirty = true;
                Some((id, now))
            }
            (Some(_), _) | (_, Some(_)) => {
                prefs.session.timer_task_id = None;
                prefs.session.timer_started_at = None;
                prefs_dirty = true;
                None
            }
            _ => None,
        };
        if repo.is_dirty()
            && let Err(e) = save_store(&mut repo)
        {
            log::warn!("启动时写回计时失败: {e}");
        }
        if prefs_dirty && let Err(e) = save_prefs(&prefs) {
            log::warn!("启动时写回会话现场失败: {e}");
        }
        Self {
            inner: Arc::new(Mutex::new(AppStateInner {
                repo,
                prefs,
                nav,
                nav_before_settings: AppNav::Today,
                active_project_id,
                active_tag_id,
                active_thread_id,
                save_status: SaveStatus::default(),
                palette_open: false,
                notifications_open: false,
                selected_task_id,
                kb_current_file: None,
                kb_pending_query: None,
                last_tick: now,
                active_timer,
            })),
        }
    }

    pub fn with<R>(&self, f: impl FnOnce(&AppStateInner) -> R) -> R {
        // 中毒也继续用：数据还在，只是之前某个回调 panic 过。直接 unwrap 会
        // 让此后每一次读写都 panic，整个应用卡死在一个已经坏掉的锁上。
        f(&self.inner.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn with_mut<R>(&self, f: impl FnOnce(&mut AppStateInner) -> R) -> R {
        f(&mut self.inner.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Export under the state lock, then serialize and write on a background thread.
    /// A newer export supersedes an older in-flight write.
    pub fn persist_if_dirty(&self) {
        let Some((snapshot, messages_serial)) = self.take_dirty_snapshot() else {
            return;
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

    /// Shell id from General settings. Empty and `auto` follow the host default.
    #[allow(dead_code)]
    pub fn terminal_program(&self) -> String {
        self.with(|s| s.prefs.general.terminal_shell.clone())
    }

    pub fn persist_prefs(&self) {
        self.with(|s| {
            if let Err(e) = save_prefs(&s.prefs) {
                log::warn!("保存 prefs 失败: {e}");
            }
        });
    }

    /// Write the open page, thread, task, and running timer into `prefs.json`.
    pub fn remember_session(&self) {
        let changed = self.with_mut(|s| {
            let next = wb_domain::UiSession {
                nav: Some(s.nav.id().into()),
                thread_id: s.active_thread_id.clone(),
                task_id: s.selected_task_id.clone(),
                project_id: s.active_project_id.clone(),
                tag_id: s.active_tag_id.clone(),
                timer_task_id: s.active_timer.as_ref().map(|(id, _)| id.clone()),
                timer_started_at: s.active_timer.as_ref().map(|(_, started)| *started),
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
