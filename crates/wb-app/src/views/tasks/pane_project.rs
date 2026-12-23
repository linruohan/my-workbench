//! 任务面板的项目归档、重命名与标题同步。

use super::*;

impl TasksPane {
    pub(in crate::views::tasks) fn archive_active_project(&mut self, cx: &mut Context<Self>) {
        let pid = self.state.with(|s| s.active_project_id.clone());
        let Some(pid) = pid else {
            return;
        };
        self.state.with_mut(|s| {
            s.repo.set_project_archived(&pid, true);
            s.active_project_id = None;
            s.nav = AppNav::Inbox;
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn rename_active_project(
        &mut self,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let pid = self.state.with(|s| s.active_project_id.clone());
        let Some(pid) = pid else {
            return;
        };
        if title.trim().is_empty() {
            return;
        }
        self.state.with_mut(|s| {
            s.repo.rename_project(&pid, title);
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn sync_project_title(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (pid, title) = self.state.with(|s| {
            let pid = s.active_project_id.clone();
            let title = pid
                .as_ref()
                .and_then(|id| s.repo.list_projects().into_iter().find(|p| &p.id == id))
                .map(|p| p.title)
                .unwrap_or_default();
            (pid, title)
        });
        if pid == self.project_title_id {
            return;
        }
        self.project_title_id = pid;
        self.project_title.update(cx, |input, cx| {
            input.set_value(title, window, cx);
        });
    }
}
