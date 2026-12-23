//! 任务面板：捕获、完成、排期与计时。

use super::*;

impl TasksPane {
    pub(in crate::views::tasks) fn submit_capture(&mut self, text: &str, cx: &mut Context<Self>) {
        let now = wb_store::now_ms();
        let mut parsed = parse_quick_capture(text, now, None);
        let state = self.state.clone();
        fill_capture_reminders(&mut parsed, |due| default_remind_at(&state, due));
        self.state.with_mut(|s| {
            let mut project_id = parsed
                .project_id
                .clone()
                .unwrap_or_else(|| INBOX_PROJECT_ID.to_string());
            if let Some(ref title) = parsed.project_title {
                if let Some(existing) = s
                    .repo
                    .list_projects()
                    .into_iter()
                    .find(|p| p.title == *title)
                {
                    project_id = existing.id;
                } else {
                    project_id = s.repo.create_project(title).id;
                }
            }
            let mut task = s.repo.create_task(&parsed.title, Some(&project_id));
            apply_schedule_patch(
                &mut task,
                &SchedulePatch {
                    due_day: Some(parsed.due_day),
                    due_with_time: Some(parsed.due_with_time),
                    deadline_day: Some(parsed.deadline_day),
                    deadline_with_time: Some(parsed.deadline_with_time),
                    remind_at: Some(parsed.remind_at),
                    deadline_remind_at: Some(parsed.deadline_remind_at),
                },
            );
            s.repo.upsert_task(task);
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn toggle_done(&mut self, id: &str, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if let Some(t) = s.repo.get_task(id).cloned() {
                if t.is_done {
                    s.repo.incomplete_task(id);
                } else {
                    s.repo.complete_task(id);
                }
            }
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn schedule_day(
        &mut self,
        id: &str,
        day: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.state.with_mut(|s| {
            if let Some(mut task) = s.repo.get_task(id).cloned() {
                if day.is_none() {
                    clear_plan_fields(&mut task);
                } else {
                    apply_schedule_patch(
                        &mut task,
                        &SchedulePatch {
                            due_day: Some(day),
                            due_with_time: Some(None),
                            deadline_day: None,
                            deadline_with_time: None,
                            remind_at: Some(None),
                            deadline_remind_at: None,
                        },
                    );
                }
                s.repo.upsert_task(task);
            }
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn schedule_selected_at_hour(
        &mut self,
        day: &str,
        hour: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.state.with(|s| s.selected_task_id.clone()) else {
            return;
        };
        let Some(ms) = at_local_time(day, hour, 0) else {
            return;
        };
        let fallback = default_remind_at(&self.state, ms);
        self.state.with_mut(|s| {
            if let Some(mut task) = s.repo.get_task(&id).cloned() {
                let remind_at = remind_for_moved_clock(&task, ms, fallback);
                apply_schedule_patch(
                    &mut task,
                    &SchedulePatch {
                        due_day: Some(None),
                        due_with_time: Some(Some(ms)),
                        deadline_day: None,
                        deadline_with_time: None,
                        remind_at: Some(remind_at),
                        deadline_remind_at: None,
                    },
                );
                s.repo.upsert_task(task);
            }
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn schedule_view_day(&self) -> String {
        let today = self.state.today();
        add_local_days(&today, self.schedule_day_offset).unwrap_or(today)
    }

    pub(in crate::views::tasks) fn delete_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let confirm = self.state.with(|s| s.prefs.general.confirm_before_delete);
        if confirm && self.pending_delete_id.as_deref() != Some(id) {
            self.pending_delete_id = Some(id.to_string());
            cx.notify();
            return;
        }
        self.pending_delete_id = None;
        self.state.with_mut(|s| {
            s.repo.delete_task(id);
            if s.selected_task_id.as_deref() == Some(id) {
                s.selected_task_id = None;
            }
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    /// Board lanes: 0 = planned, 1 = unscheduled, 2 = done.
    pub(in crate::views::tasks) fn place_in_lane(
        &mut self,
        id: &str,
        lane: u8,
        cx: &mut Context<Self>,
    ) {
        let today = self.state.today();
        self.state.with_mut(|s| match lane {
            2 => {
                s.repo.complete_task(id);
            }
            1 => {
                if s.repo.get_task(id).is_some_and(|task| task.is_done) {
                    s.repo.incomplete_task(id);
                }
                if let Some(mut task) = s.repo.get_task(id).cloned() {
                    clear_plan_fields(&mut task);
                    s.repo.upsert_task(task);
                }
            }
            _ => {
                if s.repo.get_task(id).is_some_and(|task| task.is_done) {
                    s.repo.incomplete_task(id);
                }
                if let Some(mut task) = s.repo.get_task(id).cloned() {
                    if task.due_day.is_none() && task.due_with_time.is_none() {
                        apply_schedule_patch(
                            &mut task,
                            &SchedulePatch {
                                due_day: Some(Some(today)),
                                due_with_time: Some(None),
                                deadline_day: None,
                                deadline_with_time: None,
                                remind_at: None,
                                deadline_remind_at: None,
                            },
                        );
                        s.repo.upsert_task(task);
                    }
                }
            }
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn toggle_timer(&mut self, id: &str, cx: &mut Context<Self>) {
        // 合并磁盘与吸收跑表可能等文件锁，先放到后台，再在界面上切换计时。
        let state = self.state.clone();
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let absorb_state = state.clone();
            cx.background_executor()
                .spawn(async move {
                    absorb_state.absorb_disk_writes();
                    absorb_state.absorb_timer_from_prefs();
                })
                .await;
            this.update(cx, |this, cx| this.apply_timer_toggle(&id, cx))
                .ok();
        })
        .detach();
    }

    fn apply_timer_toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        let today = self.state.today();
        let now = now_ms();
        self.ensure_task_cache();
        let blocked = self.state.with(|s| {
            let timing_this = s.active_timer.as_ref().is_some_and(|(tid, _)| tid == id);
            !timing_this && task_has_children(&self.task_cache, id)
        });
        if blocked {
            return;
        }
        self.state.with_mut(|s| {
            if let Some((tid, started)) = s.active_timer.take() {
                if let Some(mut task) = s.repo.get_task(&tid).cloned() {
                    settle_timer_segment(&mut task, &today, now - started, now);
                    s.repo.upsert_task(task);
                }
                if tid == id {
                    s.timer_revision = s.timer_revision.saturating_add(1);
                    return;
                }
            }
            s.active_timer = Some((id.to_string(), now));
            s.selected_task_id = Some(id.to_string());
            s.timer_revision = s.timer_revision.saturating_add(1);
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        self.state.remember_session();
        cx.notify();
    }

    pub(in crate::views::tasks) fn add_subtask(
        &mut self,
        parent_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let child_id = self.state.with_mut(|s| {
            let parent = s.repo.get_task(parent_id).cloned()?;
            let child = create_task_draft(
                "子任务",
                Some(&parent.project_id),
                Some(parent_id),
                now_ms(),
            );
            let id = child.id.clone();
            s.repo.upsert_task(child);
            s.selected_task_id = Some(id.clone());
            Some(id)
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        if let Some(id) = child_id {
            self.open_task_dialog(Some(id), window, cx);
        }
        cx.notify();
    }

    pub(in crate::views::tasks) fn select_task(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending_delete_id.as_deref() != Some(id) {
            self.pending_delete_id = None;
        }
        self.state
            .with_mut(|s| s.selected_task_id = Some(id.to_string()));
        self.state.remember_session();
        self.open_task_dialog(Some(id.to_string()), window, cx);
        cx.notify();
    }

    pub fn focus_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.with(|s| s.nav) == AppNav::Tags {
            return;
        }
        self.capture.focus_handle(cx).focus(window, cx);
    }
}
