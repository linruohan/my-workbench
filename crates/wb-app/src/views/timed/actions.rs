//! 定时任务的打开、执行与到期推进。

use super::*;

impl TimedPane {
    pub(in crate::views::timed) fn open_create(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_draft(window, cx);
        self.present_composer(window, cx);
    }

    pub(in crate::views::timed) fn begin_edit(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = self.state.with(|s| s.repo.get_timed_task(id).cloned());
        let Some(task) = task else {
            return;
        };
        self.editing_id = Some(id.to_string());
        self.pending_delete_id = None;
        self.open_id = Some(id.to_string());
        self.end_limited = false;
        Self::set_input(&self.title, task.title.clone(), window, cx);
        Self::set_input(&self.command, task.command.clone(), window, cx);
        Self::set_input(&self.once_day, format_local_day(now_ms()), window, cx);
        Self::set_input(&self.custom_end_at, "18:00".into(), window, cx);
        match task.schedule {
            Some(TimedSchedule::Preset { preset, at_time }) => {
                self.pick = SchedulePick::Preset(preset);
                Self::set_input(&self.custom_at, at_time, window, cx);
            }
            Some(TimedSchedule::Once { at }) => {
                self.pick = SchedulePick::Once;
                let (hour, minute) = local_hour_minute(at);
                Self::set_input(&self.once_day, format_local_day(at), window, cx);
                Self::set_input(
                    &self.custom_at,
                    format!("{hour:02}:{minute:02}"),
                    window,
                    cx,
                );
            }
            Some(TimedSchedule::Custom {
                every,
                unit,
                at_time,
                end_mode,
                end_date,
                end_time,
            }) => {
                self.pick = SchedulePick::Custom;
                self.custom_unit = unit;
                self.end_limited = matches!(end_mode, EndMode::OnDate);
                Self::set_input(&self.custom_every, every.to_string(), window, cx);
                Self::set_input(&self.custom_at, at_time, window, cx);
                Self::set_input(&self.custom_end, end_date.unwrap_or_default(), window, cx);
                Self::set_input(
                    &self.custom_end_at,
                    end_time.unwrap_or_else(|| "23:59".into()),
                    window,
                    cx,
                );
            }
            None => {
                self.pick = SchedulePick::Preset(TimedSchedulePreset::Daily);
            }
        }
        self.present_composer(window, cx);
    }

    pub(in crate::views::timed) fn open_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.open_id.as_deref() != Some(id) {
            self.detail_tab = TimedDetailTab::Detail;
            self.pending_delete_id = None;
        }
        self.open_id = Some(id.to_string());
        cx.notify();
    }

    pub(in crate::views::timed) fn close_task(&mut self, cx: &mut Context<Self>) {
        self.open_id = None;
        self.pending_delete_id = None;
        cx.notify();
    }

    pub(in crate::views::timed) fn after_deliver(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    pub(in crate::views::timed) fn run_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let task = self.state.with(|s| s.repo.get_timed_task(id).cloned());
        let Some(task) = task else {
            return;
        };
        fire_timed_task(&self.state, &task, cx, |this, cx| {
            this.after_deliver(cx);
        });
        self.after_deliver(cx);
    }

    pub(in crate::views::timed) fn skip_once(&mut self, id: &str, cx: &mut Context<Self>) {
        let task = self.state.with(|s| s.repo.get_timed_task(id).cloned());
        let Some(task) = task else {
            return;
        };
        skip_timed_task(&self.state, &task, cx);
        cx.notify();
    }

    pub(in crate::views::timed) fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let confirm = self.state.with(|s| s.prefs.general.confirm_before_delete);
        if confirm && self.pending_delete_id.as_deref() != Some(id) {
            self.pending_delete_id = Some(id.to_string());
            cx.notify();
            return;
        }
        self.pending_delete_id = None;
        if self.editing_id.as_deref() == Some(id) {
            self.editing_id = None;
        }
        if self.open_id.as_deref() == Some(id) {
            self.open_id = None;
        }
        self.state.with_mut(|s| s.repo.delete_timed_task(id));
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::timed) fn toggle_enabled(&mut self, id: &str, cx: &mut Context<Self>) {
        let now = now_ms();
        self.state.with_mut(|s| {
            if let Some(task) = s.repo.get_timed_task(id).cloned() {
                let task = set_timed_task_enabled(&task, !task.enabled, now);
                s.repo.upsert_timed_task(task);
            }
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub fn tick_due(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        // 错过超过宽容期（比如睡了一晚、应用一直没开）的任务：之前只停在
        // 「已错过」，不手动点一次就永远不会再执行，等于静默停摆；
        // 这里把它推进到下一次未来时点，并留一条「已跳过」记录。
        let missed: Vec<TimedTask> = self.state.with(|s| {
            s.repo
                .list_timed_tasks()
                .into_iter()
                .filter(|task| is_timed_task_missed(task, now, TIMED_TASK_MISS_GRACE_MS))
                .collect()
        });
        let skipped = !missed.is_empty();
        for task in missed {
            skip_timed_task(&self.state, &task, cx);
        }
        let due: Vec<_> = self.state.with(|s| {
            s.repo
                .list_timed_tasks()
                .into_iter()
                .filter(|t| is_timed_task_auto_due(t, now))
                .collect()
        });
        if skipped {
            cx.notify();
        }
        if due.is_empty() {
            return;
        }
        for task in due {
            fire_timed_task(&self.state, &task, cx, |this, cx| {
                this.after_deliver(cx);
            });
        }
        self.after_deliver(cx);
    }
}
