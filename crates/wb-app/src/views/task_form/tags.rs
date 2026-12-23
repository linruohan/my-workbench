//! 任务表单的标签、子任务与展示文案。

use super::*;

impl TaskForm {
    pub(in crate::views::task_form) fn add_tag(&mut self, title: &str, cx: &mut Context<Self>) {
        let title = title.trim();
        if title.is_empty() {
            return;
        }
        let id = self.state.with_mut(|s| s.repo.create_tag(title).id);
        self.attach_tag(&id, cx);
        crate::state::persist_in_background(self.state.clone(), cx);
    }

    /// 把标签挂到当前表单。已保存的任务会立刻写入绑定。
    pub(in crate::views::task_form) fn attach_tag(&mut self, tag_id: &str, cx: &mut Context<Self>) {
        if !self.tag_ids.iter().any(|id| id == tag_id) {
            self.tag_ids.push(tag_id.to_string());
        }
        if let Some(task_id) = self.task_id.clone() {
            self.state
                .with_mut(|s| s.repo.add_tag_to_task(&task_id, tag_id));
            crate::state::persist_in_background(self.state.clone(), cx);
        }
        cx.notify();
    }

    /// 从当前任务拿掉标签。已保存的任务会立刻解除绑定，标签本身仍留在标签库。
    pub(in crate::views::task_form) fn remove_tag(&mut self, tag_id: &str, cx: &mut Context<Self>) {
        self.tag_ids.retain(|id| id != tag_id);
        if let Some(task_id) = self.task_id.clone() {
            self.state
                .with_mut(|s| s.repo.remove_tag_from_task(&task_id, tag_id));
            crate::state::persist_in_background(self.state.clone(), cx);
        }
        cx.notify();
    }

    pub(in crate::views::task_form) fn bound_tags(&self) -> Vec<(String, String)> {
        self.state.with(|s| {
            let tags = s.repo.list_tags();
            self.tag_ids
                .iter()
                .filter_map(|id| {
                    tags.iter()
                        .find(|tag| &tag.id == id)
                        .map(|tag| (tag.id.clone(), tag.title.clone()))
                })
                .collect()
        })
    }

    pub(in crate::views::task_form) fn add_subtask(&mut self, title: &str, cx: &mut Context<Self>) {
        if let Some(parent_id) = self.task_id.clone() {
            let project_id = self.project_id.clone();
            self.state.with_mut(|s| {
                let child = create_task_draft(title, Some(&project_id), Some(&parent_id), now_ms());
                s.repo.upsert_task(child);
            });
            crate::state::persist_in_background(self.state.clone(), cx);
        } else {
            self.pending_subtasks.push(title.to_string());
        }
        cx.notify();
    }

    pub(in crate::views::task_form) fn project_label(&self) -> String {
        self.state.with(|s| {
            s.repo
                .list_projects()
                .into_iter()
                .find(|project| project.id == self.project_id)
                .map(|project| project.title)
                .unwrap_or_else(|| "收件箱".into())
        })
    }

    pub(in crate::views::task_form) fn tag_label(&self) -> String {
        if self.tag_ids.is_empty() {
            return "选择或新建标签".into();
        }
        self.state.with(|s| {
            let titles: Vec<String> = self
                .tag_ids
                .iter()
                .filter_map(|id| s.repo.list_tags().into_iter().find(|tag| &tag.id == id))
                .map(|tag| format!("#{}", tag.title))
                .collect();
            if titles.is_empty() {
                "选择或新建标签".into()
            } else {
                titles.join(" ")
            }
        })
    }

    pub(in crate::views::task_form) fn repeat_label(&self) -> String {
        match self.repeat {
            Some(TimedSchedulePreset::Daily) => "每天".into(),
            Some(TimedSchedulePreset::Weekdays) => "工作日".into(),
            Some(TimedSchedulePreset::Weekly) => "每周".into(),
            Some(TimedSchedulePreset::Monthly) => "每月".into(),
            Some(TimedSchedulePreset::Hourly) => "每小时".into(),
            None => "+ 添加重复".into(),
        }
    }
}
