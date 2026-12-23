//! 任务面板的标签编辑。

use super::*;

impl TasksPane {
    pub(in crate::views::tasks) fn begin_tag_edit(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = self.state.with(|s| {
            s.repo
                .list_tags()
                .into_iter()
                .find(|tag| tag.id == id)
                .map(|tag| tag.title)
                .unwrap_or_default()
        });
        self.editing_tag_id = Some(id.to_string());
        self.pending_delete_tag_id = None;
        self.tag_title.update(cx, |input, cx| {
            input.set_value(title, window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    pub(in crate::views::tasks) fn commit_tag_edit(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing_tag_id.clone() else {
            return;
        };
        let title = self.tag_title.read(cx).value().to_string();
        let saved = self
            .state
            .with_mut(|s| s.repo.rename_tag(&id, title.trim()));
        if saved {
            self.editing_tag_id = None;
            crate::state::persist_in_background(self.state.clone(), cx);
        }
        cx.notify();
    }

    pub(in crate::views::tasks) fn delete_tag(&mut self, id: &str, cx: &mut Context<Self>) {
        let confirm = self.state.with(|s| s.prefs.general.confirm_before_delete);
        if confirm && self.pending_delete_tag_id.as_deref() != Some(id) {
            self.pending_delete_tag_id = Some(id.to_string());
            cx.notify();
            return;
        }
        self.pending_delete_tag_id = None;
        if self.editing_tag_id.as_deref() == Some(id) {
            self.editing_tag_id = None;
        }
        self.state.with_mut(|s| {
            s.repo.delete_tag(id);
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    pub(in crate::views::tasks) fn toggle_skip_weekends(&mut self, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            s.prefs.planner_skip_weekends = !s.prefs.planner_skip_weekends;
        });
        self.state.persist_prefs();
        cx.notify();
    }
}
