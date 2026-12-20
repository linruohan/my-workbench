//! 任务表单装载、状态与提醒切换。

use super::*;

impl TaskForm {
    pub fn load_new(&mut self, project_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.task_id = None;
        self.project_id = if project_id.is_empty() {
            INBOX_PROJECT_ID.to_string()
        } else {
            project_id.to_string()
        };
        self.status = TaskStatus::Todo;
        self.repeat = None;
        self.repeat_open = false;
        self.tag_ids.clear();
        self.pending_subtasks.clear();
        self.title
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.notes
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.subtask
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.tag_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        write_picker(&self.start, None, window, cx);
        write_picker(&self.deadline, None, window, cx);
        let default_remind = self.default_remind();
        self.plan_remind = default_remind;
        self.deadline_remind = default_remind;
        cx.notify();
    }

    fn default_remind(&self) -> ReminderOptionId {
        let raw = self.state.with(|s| s.prefs.general.default_remind.clone());
        ReminderOptionId::parse(&raw).unwrap_or(ReminderOptionId::M15)
    }

    pub fn load_existing(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let loaded = self.state.with(|s| {
            s.repo.get_task(id).cloned().map(|task| {
                let tags = s
                    .repo
                    .tags_for_task(&task.id)
                    .into_iter()
                    .map(|tag| tag.id)
                    .collect::<Vec<_>>();
                (task, tags)
            })
        });
        let Some((task, tags)) = loaded else {
            return;
        };
        let start_ms = task.due_with_time.or_else(|| {
            task.due_day
                .as_deref()
                .and_then(|day| at_local_time(day, 9, 0))
        });
        let deadline_ms = task.deadline_with_time.or_else(|| {
            task.deadline_day
                .as_deref()
                .and_then(|day| at_local_time(day, 18, 0))
        });
        self.task_id = Some(task.id.clone());
        self.project_id = task.project_id.clone();
        self.status = TaskStatus::from_task(&task);
        self.repeat = task_repeat_preset(&task);
        self.repeat_open = self.repeat.is_some();
        self.plan_remind = remind_option_of(start_ms, task.remind_at);
        self.deadline_remind = remind_option_of(deadline_ms, task.deadline_remind_at);
        self.tag_ids = tags;
        self.pending_subtasks.clear();
        self.title.update(cx, |input, cx| {
            input.set_value(task.title.clone(), window, cx)
        });
        self.notes.update(cx, |input, cx| {
            input.set_value(task.notes.clone(), window, cx)
        });
        self.subtask
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.tag_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        write_picker(&self.start, start_ms, window, cx);
        write_picker(&self.deadline, deadline_ms, window, cx);
        cx.notify();
    }

    pub fn set_project(&mut self, project_id: String, cx: &mut Context<Self>) {
        self.project_id = project_id;
        cx.notify();
    }

    pub(in crate::views::task_form) fn set_status(
        &mut self,
        status: TaskStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.status = status;
        match status {
            TaskStatus::Todo => write_picker(&self.start, None, window, cx),
            TaskStatus::Doing if picker_ms(&self.start, cx).is_none() => {
                write_picker(&self.start, Some(now_ms()), window, cx);
            }
            TaskStatus::Doing | TaskStatus::Done => {}
        }
        cx.notify();
    }

    pub fn set_repeat(&mut self, preset: Option<TimedSchedulePreset>, cx: &mut Context<Self>) {
        self.repeat = preset;
        self.repeat_open = true;
        cx.notify();
    }

    pub fn set_plan_remind(&mut self, option: ReminderOptionId, cx: &mut Context<Self>) {
        self.plan_remind = option;
        cx.notify();
    }

    pub fn set_deadline_remind(&mut self, option: ReminderOptionId, cx: &mut Context<Self>) {
        self.deadline_remind = option;
        cx.notify();
    }

    pub fn toggle_repeat(&mut self, cx: &mut Context<Self>) {
        self.repeat_open = !self.repeat_open;
        cx.notify();
    }

    pub fn toggle_tag(&mut self, tag_id: &str, cx: &mut Context<Self>) {
        if self.tag_ids.iter().any(|id| id == tag_id) {
            self.remove_tag(tag_id, cx);
        } else {
            self.attach_tag(tag_id, cx);
        }
    }
}
