//! 任务表单的保存、删除与复制。

use super::*;

impl TaskForm {
    pub fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let title = self.title.read(cx).value().trim().to_string();
        if title.is_empty() {
            return false;
        }
        let notes = self.notes.read(cx).value().to_string();
        let start_ms = match self.status {
            TaskStatus::Doing => picker_ms(&self.start, cx).or_else(|| Some(now_ms())),
            TaskStatus::Todo | TaskStatus::Done => picker_ms(&self.start, cx),
        };
        let deadline_ms = picker_ms(&self.deadline, cx);
        let project_id = self.project_id.clone();
        let status = self.status;
        let repeat = self.repeat;
        let tag_ids = self.tag_ids.clone();
        let plan_remind = self.plan_remind;
        let deadline_remind = self.deadline_remind;
        let pending = self.pending_subtasks.clone();
        let existing_id = self.task_id.clone();

        let saved_id = self.state.with_mut(|s| {
            let mut task = if let Some(id) = existing_id.as_deref() {
                s.repo
                    .get_task(id)
                    .cloned()
                    .unwrap_or_else(|| create_task_draft(&title, Some(&project_id), None, None))
            } else {
                create_task_draft(&title, Some(&project_id), None, None)
            };
            task.title = title;
            task.notes = notes;
            task.project_id = project_id.clone();
            if start_ms.is_some() {
                task.due_with_time = start_ms;
                task.due_day = None;
            } else {
                task.due_with_time = None;
                task.due_day = None;
            }
            if deadline_ms.is_some() {
                task.deadline_with_time = deadline_ms;
                task.deadline_day = None;
            } else {
                task.deadline_with_time = None;
                task.deadline_day = None;
            }
            task.remind_at = start_ms.and_then(|due| shift_remind_at(due, plan_remind));
            task.deadline_remind_at =
                deadline_ms.and_then(|due| shift_remind_at(due, deadline_remind));
            let now = now_ms();
            match status {
                TaskStatus::Done if !task.is_done => mark_task_complete(&mut task, now),
                TaskStatus::Todo | TaskStatus::Doing if task.is_done => {
                    mark_task_incomplete(&mut task, now);
                }
                _ => task.updated_at = now,
            }
            let _ = set_task_repeat_preset(&mut task, repeat);
            let id = task.id.clone();
            s.repo.upsert_task(task);
            let current = s.repo.tags_for_task(&id);
            for tag in &current {
                if !tag_ids.iter().any(|kept| kept == &tag.id) {
                    s.repo.remove_tag_from_task(&id, &tag.id);
                }
            }
            for tag_id in &tag_ids {
                s.repo.add_tag_to_task(&id, tag_id);
            }
            if existing_id.is_none() {
                for child_title in &pending {
                    let child = create_task_draft(child_title, Some(&project_id), Some(&id), None);
                    s.repo.upsert_task(child);
                }
            }
            id
        });
        self.task_id = Some(saved_id);
        self.pending_subtasks.clear();
        self.state.persist_if_dirty();
        cx.notify();
        true
    }

    pub fn delete(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.task_id.clone() else {
            return true;
        };
        self.state.with_mut(|s| {
            s.repo.delete_task(&id);
            if s.selected_task_id.as_deref() == Some(id.as_str()) {
                s.selected_task_id = None;
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
        true
    }

    pub fn duplicate(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.save(cx) {
            return false;
        }
        let Some(id) = self.task_id.clone() else {
            return false;
        };
        self.state.with_mut(|s| {
            let Some(task) = s.repo.get_task(&id).cloned() else {
                return;
            };
            let tags = s.repo.tags_for_task(&id);
            let mut copy = create_task_draft(
                &format!("{} 副本", task.title.trim()),
                Some(&task.project_id),
                task.parent_id.as_deref(),
                None,
            );
            copy.notes = task.notes.clone();
            copy.due_day = task.due_day.clone();
            copy.due_with_time = task.due_with_time;
            copy.deadline_day = task.deadline_day.clone();
            copy.deadline_with_time = task.deadline_with_time;
            copy.remind_at = task.remind_at;
            copy.deadline_remind_at = task.deadline_remind_at;
            copy.repeat_cfg_id = task.repeat_cfg_id.clone();
            copy.time_estimate = task.time_estimate;
            let copy_id = copy.id.clone();
            s.repo.upsert_task(copy);
            for tag in tags {
                s.repo.add_tag_to_task(&copy_id, &tag.id);
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
        true
    }
}
