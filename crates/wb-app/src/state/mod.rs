use std::sync::{Arc, Mutex};
use wb_domain::{AppPrefs, ThemeModePref, format_local_day, now_ms};
use wb_store::{
    MemoryWorkbenchRepository, SaveStatus, load_prefs, merge_disk_into_repo, save_prefs,
};

/// Crash recovery only counts a short slice. A later relaunch must not add the
/// hours the app was closed onto a running timer.
const TIMER_RECOVER_CAP_MS: i64 = 20_000;

mod load;
mod nav;
mod save;

pub use nav::AppNav;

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
    pub fn absorb_disk_writes(&self) -> bool {
        self.with_mut(|s| match merge_disk_into_repo(&mut s.repo) {
            Ok(changed) => changed,
            Err(err) => {
                log::warn!("合并磁盘快照失败: {err:#}");
                false
            }
        })
    }

    /// Shell id from General settings. Empty and `auto` follow the host default.
    #[allow(dead_code)]
    pub fn terminal_program(&self) -> String {
        self.with(|s| s.prefs.general.terminal_shell.clone())
    }

    pub fn persist_prefs(&self) {
        self.absorb_timer_from_prefs();
        self.with(|s| {
            if let Err(e) = save_prefs(&s.prefs) {
                log::warn!("保存 prefs 失败: {e}");
            }
        });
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
        self.absorb_timer_from_prefs();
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
