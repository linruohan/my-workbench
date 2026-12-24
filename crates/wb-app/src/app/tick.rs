//! 定时刷新与按住说话轮询。

use super::*;

impl WorkbenchApp {
    pub(super) fn on_tick(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        self.settle_timer_checkpoint();
        self.state.remember_session();
        self.timed.update(cx, |timed, cx| timed.tick_due(cx));
        self.refresh_workspace_sessions_in_background(cx);
        self.focus_pending_hadron_session(cx);
        // Keep timer UI fresh while a timer is running.
        let timing = self.state.with(|s| s.active_timer.is_some());
        if timing {
            self.tasks.update(cx, |_, cx| cx.notify());
        }
        let due_reminds: Vec<(String, String, bool)> = self.state.with_mut(|s| {
            s.repo.wake_snoozed_notifications(now);
            let mut due = Vec::new();
            let due_ids: Vec<String> = s
                .repo
                .tasks()
                .filter(|task| {
                    !task.is_done
                        && (task.remind_at.is_some_and(|at| at <= now)
                            || task.deadline_remind_at.is_some_and(|at| at <= now))
                })
                .map(|task| task.id.clone())
                .collect();
            for id in due_ids {
                let Some(task) = s.repo.get_task(&id).cloned() else {
                    continue;
                };
                let mut next = task.clone();
                if task.remind_at.is_some_and(|at| at <= now) {
                    due.push((task.id.clone(), task.title.clone(), false));
                    next.remind_at = None;
                }
                if task.deadline_remind_at.is_some_and(|at| at <= now) {
                    due.push((task.id.clone(), task.title.clone(), true));
                    next.deadline_remind_at = None;
                }
                s.repo.upsert_task(next);
            }
            s.last_tick = now;
            due
        });
        let has_due = !due_reminds.is_empty();
        for (id, title, is_deadline) in due_reminds {
            if is_deadline {
                self.state.push_notification(
                    wb_domain::NotificationKind::DeadlineRemind,
                    &title,
                    "截止提醒",
                    Some(&id),
                );
            } else {
                self.state.push_notification(
                    wb_domain::NotificationKind::TaskRemind,
                    &title,
                    "计划提醒",
                    Some(&id),
                );
            }
        }
        self.state.remember_session();
        // 通知面板只需要「最近 + 未处理」的，旧条目定期清掉，否则快照只会越来越胖。
        let pruned = self.state.with_mut(|s| s.repo.prune_notifications(now));
        // 知识库面板一直开着时也定期感知外部新建 / 删除 / 改名的文件。
        if self.state.with(|s| s.nav == AppNav::Knowledge) {
            self.knowledge
                .update(cx, |pane, cx| pane.rescan_if_stale(cx));
        }
        if timing || has_due || pruned > 0 {
            cx.notify();
        }
        // 合并磁盘、吸收跑表与导出快照可能等文件锁，放到后台，避免 tick 卡住界面。
        let state = self.state.clone();
        cx.spawn(async move |this, cx| {
            let changed = cx
                .background_executor()
                .spawn(async move {
                    let timer_changed = state.absorb_timer_from_prefs();
                    timer_changed || state.persist_if_dirty()
                })
                .await;
            if changed {
                this.update(cx, |_, cx| cx.notify()).ok();
            }
        })
        .detach();
    }

    pub(super) fn on_ptt_poll(&mut self, cx: &mut Context<Self>) {
        self.focus_pending_hadron_session(cx);
        let held = wb_host::voice_ptt_is_held();
        let mut dirty = false;
        if self.ptt_held != held {
            self.ptt_held = held;
            dirty = true;
        }
        if let Some(pending) = wb_host::voice_ptt_take_pending() {
            match pending {
                wb_host::VoicePending::Text(text) => {
                    // Paste failed inside the host, so surface the text instead
                    // of losing it. The notification body is selectable.
                    self.state.push_notification(
                        wb_domain::NotificationKind::System,
                        "语音已转写（未能自动粘贴）",
                        &text,
                        None,
                    );
                }
                wb_host::VoicePending::Error(message) => {
                    self.state.push_notification(
                        wb_domain::NotificationKind::System,
                        "语音输入",
                        &message,
                        None,
                    );
                }
            }
            dirty = true;
        }
        if dirty {
            cx.notify();
        }
    }
}
