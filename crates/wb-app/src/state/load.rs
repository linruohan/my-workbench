//! 启动时载入仓库、偏好与会话现场。

use super::{AppNav, AppState, AppStateInner, TIMER_RECOVER_CAP_MS, apply_host_runtime_prefs};
use std::sync::{Arc, Mutex};
use wb_domain::{format_local_day, settle_timer_segment};
use wb_store::{SaveStatus, load_prefs, load_store_detailed, now_ms, save_prefs, save_store};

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
                prefs.session.timer_revision = prefs.session.timer_revision.saturating_add(1);
                prefs_dirty = true;
                Some((id, now))
            }
            (Some(_), _) | (_, Some(_)) => {
                prefs.session.timer_task_id = None;
                prefs.session.timer_started_at = None;
                prefs.session.timer_revision = prefs.session.timer_revision.saturating_add(1);
                prefs_dirty = true;
                None
            }
            _ => None,
        };
        let timer_revision = prefs.session.timer_revision;
        if repo.is_dirty()
            && let Err(e) = save_store(&mut repo)
        {
            log::warn!("启动时写回计时失败: {e}");
        }
        if prefs_dirty && let Err(e) = save_prefs(&prefs) {
            log::warn!("启动时写回会话现场失败: {e}");
        }
        apply_host_runtime_prefs(&prefs);
        Self {
            inner: Arc::new(Mutex::new(AppStateInner {
                repo,
                prefs,
                nav,
                nav_before_settings: AppNav::Today,
                active_project_id,
                active_tag_id,
                save_status: SaveStatus::default(),
                palette_open: false,
                notifications_open: false,
                selected_task_id,
                kb_current_file: None,
                kb_pending_query: None,
                last_tick: now,
                active_timer,
                timer_revision,
                hadron_workspace_root: None,
                hadron_workspace_index: None,
                hadron_session_id: None,
                pending_hadron_focus: None,
            })),
        }
    }
}
