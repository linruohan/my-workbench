//! 托盘、定时刷新、导航切换与退出落盘。

use super::workspace::save_workspace_state;
use super::*;

impl WorkbenchApp {
    pub(super) fn handle_tray_action(&mut self, action: TrayAction, cx: &mut Context<Self>) {
        match action {
            TrayAction::Show => {
                // 窗口被 SW_HIDE 藏到托盘后，平台层没有「活动窗口」，
                // `cx.active_window()` 会一直返回 None；此时回退到应用当前唯一的窗口句柄。
                let handle = cx
                    .active_window()
                    .or_else(|| cx.windows().into_iter().next());
                if let Some(handle) = handle {
                    let _ = handle.update(cx, |_, window, _| {
                        tray::show_main_window(window);
                    });
                }
                cx.activate(true);
            }
            TrayAction::Quit => {
                self.flush_persistent_state(cx);
                // 退出前收掉所有守护进程，避免任务管理器里残留 wb-gluon.exe。
                self.stop_gluon_daemons();
                tray::request_force_quit();
                cx.quit();
            }
        }
    }

    /// 拖拽侧栏时只更新内存，停手 400ms 才落盘。
    pub(super) fn schedule_prefs_save(&mut self, cx: &mut Context<Self>) {
        if self.prefs_save_pending {
            return;
        }
        self.prefs_save_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            this.update(cx, |this, cx| {
                this.prefs_save_pending = false;
                this.state.persist_prefs();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn set_sidebar_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = clamp_sidebar_width(width);
        let changed = self.state.with_mut(|s| {
            if (s.prefs.sidebar_width - width).abs() < 0.5 {
                false
            } else {
                s.prefs.sidebar_width = width;
                true
            }
        });
        if changed {
            self.schedule_prefs_save(cx);
            cx.notify();
        }
    }

    pub(super) fn set_right_sidebar_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = clamp_right_sidebar_width(width);
        let changed = self.state.with_mut(|s| {
            if (s.prefs.right_sidebar_width - width).abs() < 0.5 {
                false
            } else {
                s.prefs.right_sidebar_width = width;
                true
            }
        });
        if changed {
            self.schedule_prefs_save(cx);
            cx.notify();
        }
    }

    pub(super) fn checkpoint_timer(&mut self) {
        // 退出前仍要先吸收磁盘上的跑表；日常 tick 把吸收放到后台。
        self.state.absorb_timer_from_prefs();
        self.settle_timer_checkpoint();
    }

    pub(super) fn settle_timer_checkpoint(&mut self) {
        let now = now_ms();
        let today = format_local_day(now);
        self.state.with_mut(|s| {
            let Some((task_id, started)) = s.active_timer.clone() else {
                return;
            };
            let raw = now.saturating_sub(started);
            if raw < 1_000 {
                return;
            }
            // 合盖睡眠 / 休眠后的第一个 tick，间隔可能是几小时；那段时间不是工作。
            // 启动恢复路径本来就只补 20s，这里用同一口径：只记一个 tick。
            let elapsed = wb_domain::clamp_timer_elapsed(raw);
            if let Some(mut task) = s.repo.get_task(&task_id).cloned() {
                wb_domain::settle_timer_segment(&mut task, &today, elapsed, now);
                s.repo.upsert_task(task);
            }
            s.active_timer = Some((task_id, now));
        });
    }

    pub(super) fn flush_persistent_state(&mut self, cx: &mut Context<Self>) {
        // 先收编辑器里还没落盘的最后一段修改，再持久化仓储。
        self.knowledge.update(cx, |pane, cx| pane.flush_pending(cx));
        self.checkpoint_timer();
        self.state.remember_session();
        self.state.persist_prefs_blocking();
        self.state.persist_blocking();
        // 丢掉尚未落盘的后台写入，再同步写当前工作区列表。
        self.workspace_save_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        save_workspace_state(&self.workspaces, self.active_workspace);
    }
    pub(super) fn set_nav(&mut self, nav: AppNav, cx: &mut Context<Self>) {
        let previous = self.state.with(|s| s.nav);
        self.state.with_mut(|s| {
            if nav == AppNav::Settings && s.nav != AppNav::Settings {
                s.nav_before_settings = s.nav;
            }
            s.nav = nav;
            if nav != AppNav::Projects {
                s.active_project_id = None;
            }
            s.active_tag_id = None;
        });
        if nav == AppNav::Knowledge {
            // 切回知识库时重扫一次外部改动（内部有 2s 节流）。
            self.knowledge
                .update(cx, |pane, cx| pane.rescan_if_stale(cx));
        }
        if (nav == AppNav::Settings) != (previous == AppNav::Settings) {
            self.sync_open_chambers_from_disk(cx);
        }
        self.state.remember_session();
        cx.notify();
    }

    /// 打开或关闭设置时，把磁盘上的 prefs / team 同步进所有已打开的 Chamber。
    ///
    /// 读盘放到后台；套用时核对 field 路径和代次，避免切工作区后把旧快照写进新壳。
    fn sync_open_chambers_from_disk(&mut self, cx: &mut Context<Self>) {
        self.chamber_config_gen = self.chamber_config_gen.wrapping_add(1);
        let generation = self.chamber_config_gen;
        let mut chambers = vec![self.host_chamber()];
        for session in &self.open_sessions {
            if !chambers.iter().any(|chamber| chamber == &session.chamber) {
                chambers.push(session.chamber.clone());
            }
        }
        let jobs: Vec<_> = chambers
            .into_iter()
            .map(|chamber| {
                let path = chamber.read(cx).field_path().to_path_buf();
                (chamber, path)
            })
            .collect();
        let paths: Vec<_> = jobs.iter().map(|(_, path)| path.clone()).collect();
        cx.spawn(async move |this, cx| {
            let snapshots = cx
                .background_executor()
                .spawn(async move {
                    paths
                        .into_iter()
                        .map(|path| {
                            let snapshot = wb_hadron::app::load_shared_config_for_field(&path);
                            (path, snapshot)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                if this.chamber_config_gen != generation {
                    return;
                }
                for ((chamber, path), (loaded_path, snapshot)) in jobs.into_iter().zip(snapshots) {
                    if path != loaded_path {
                        continue;
                    }
                    chamber.update(cx, |chamber, cx| {
                        if chamber.field_path() == path.as_path() {
                            chamber.apply_shared_config(snapshot, cx);
                        }
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn open_notification_task(
        &mut self,
        task_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.state.with_mut(|s| {
            let Some(task) = s.repo.get_task(task_id).cloned() else {
                s.notifications_open = false;
                return false;
            };
            s.selected_task_id = Some(task.id.clone());
            if task.project_id == INBOX_PROJECT_ID {
                s.nav = AppNav::Inbox;
                s.active_project_id = None;
            } else {
                s.nav = AppNav::Projects;
                s.active_project_id = Some(task.project_id);
            }
            s.notifications_open = false;
            true
        });
        if found {
            self.state.remember_session();
            let id = task_id.to_string();
            self.tasks.update(cx, |tasks, cx| {
                tasks.open_task_dialog(Some(id), window, cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn toggle_collapsed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.collapsed = !self.collapsed;
        self.state
            .with_mut(|s| s.prefs.sidebar_collapsed = self.collapsed);
        self.state.persist_prefs();
        let width = if self.collapsed {
            48.0
        } else {
            self.state
                .with(|s| clamp_sidebar_width(s.prefs.sidebar_width))
        };
        self.sidebar_panels.update(cx, |state, cx| {
            state.resize_panel(0, px(width), window, cx);
        });
        cx.notify();
    }

    /// 显示或收起会话右栏。收起后整栏消失，不留窄条。
    pub(crate) fn set_right_collapsed(
        &mut self,
        collapsed: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_collapsed == collapsed {
            return;
        }
        self.right_collapsed = collapsed;
        self.state
            .with_mut(|s| s.prefs.right_sidebar_collapsed = collapsed);
        self.state.persist_prefs();
        cx.notify();
    }

    /// Esc 只关最上面一层宿主浮层：重命名 → 命令面板 → 通知 → 设置。
    ///
    /// 没有宿主浮层时返回 `false`，调用方应把 Escape 继续交给 chamber。
    pub(super) fn dismiss_host_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        if self.rename.is_some() {
            self.close_session_rename(cx);
            return true;
        }
        let (palette_open, notifications_open, settings_open) = self.state.with(|s| {
            (
                s.palette_open,
                s.notifications_open,
                s.nav == AppNav::Settings,
            )
        });
        if palette_open {
            self.state.with_mut(|s| s.palette_open = false);
            cx.notify();
            return true;
        }
        if notifications_open {
            self.state.with_mut(|s| s.notifications_open = false);
            cx.notify();
            return true;
        }
        if settings_open {
            let back = self.state.with(|s| s.nav_before_settings);
            self.set_nav(back, cx);
            return true;
        }
        false
    }

    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.with_mut(|s| s.palette_open = true);
        self.refresh_workspace_sessions_in_background(cx);
        let sessions = self.palette_sessions();
        self.palette.update(cx, |p, cx| {
            p.refresh_catalog(sessions, cx);
            p.focus_query(window, cx);
        });
        cx.notify();
    }
}

impl Drop for WorkbenchApp {
    /// 兜底清理：无论从哪条路径退出（窗口关闭、托盘退出、`cx.quit`），
    /// 都尽量把本应用拉起的守护进程一并停止。
    fn drop(&mut self) {
        self.stop_gluon_daemons();
    }
}
