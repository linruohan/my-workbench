//! 任务页项目弹窗。

use super::*;

impl TasksPane {
    pub fn open_project_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_title
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.project_dialog = Some(ProjectDialogKind::Create);
        self.present_project_dialog(window, cx);
    }

    pub(super) fn open_rename_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.state.with(|s| {
            s.active_project_id
                .as_ref()
                .and_then(|id| s.repo.list_projects().into_iter().find(|p| &p.id == id))
                .map(|p| p.title)
                .unwrap_or_default()
        });
        self.project_title
            .update(cx, |input, cx| input.set_value(title, window, cx));
        self.project_dialog = Some(ProjectDialogKind::Rename);
        self.present_project_dialog(window, cx);
    }

    pub(super) fn present_project_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project_dialog_open {
            return;
        }
        self.project_dialog_open = true;
        let kind = self.project_dialog.unwrap_or(ProjectDialogKind::Create);
        let title_input = self.project_title.clone();
        let pane = cx.weak_entity();
        let focus_once = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            if focus_once.replace(false) {
                title_input.update(cx, |input, cx| input.focus(window, cx));
            }
            let heading = if kind == ProjectDialogKind::Rename {
                "重命名项目"
            } else {
                "新建项目"
            };
            let confirm = if kind == ProjectDialogKind::Rename {
                "保存"
            } else {
                "创建"
            };
            let save_pane = pane.clone();
            let cancel_pane = pane.clone();
            let input = title_input.clone();
            dialog
                .title(heading)
                .w(px(420.))
                .on_cancel({
                    let cancel_pane = cancel_pane.clone();
                    move |_, _, cx| {
                        cancel_pane
                            .update(cx, |pane, cx| {
                                pane.project_dialog = None;
                                pane.project_dialog_open = false;
                                cx.notify();
                            })
                            .ok();
                        true
                    }
                })
                .child(
                    div()
                        .w_full()
                        .px_4()
                        .pb_2()
                        .child(Input::new(&input).w_full()),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .pb_2()
                        .child(
                            Button::new("cancel-project-dialog")
                                .small()
                                .label("取消")
                                .on_click({
                                    let cancel_pane = cancel_pane.clone();
                                    move |_, window, cx| {
                                        cancel_pane
                                            .update(cx, |pane, cx| {
                                                pane.project_dialog = None;
                                                pane.project_dialog_open = false;
                                                cx.notify();
                                            })
                                            .ok();
                                        window.close_dialog(cx);
                                    }
                                }),
                        )
                        .child(
                            Button::new("save-project-dialog")
                                .small()
                                .primary()
                                .label(confirm)
                                .on_click({
                                    let input = input.clone();
                                    move |_, window, cx| {
                                        let text = input.read(cx).value().to_string();
                                        let saved = save_pane
                                            .update(cx, |pane, cx| {
                                                pane.commit_project_dialog(&text, cx)
                                            })
                                            .unwrap_or(false);
                                        if saved {
                                            window.close_dialog(cx);
                                        }
                                    }
                                }),
                        ),
                )
        });
    }

    pub(super) fn commit_project_dialog(&mut self, title: &str, cx: &mut Context<Self>) -> bool {
        let title = title.trim();
        if title.is_empty() {
            return false;
        }
        let kind = self.project_dialog.take();
        self.project_dialog_open = false;
        match kind {
            Some(ProjectDialogKind::Create) => {
                self.state.with_mut(|s| {
                    let project = s.repo.create_project(title);
                    s.nav = AppNav::Projects;
                    s.active_project_id = Some(project.id);
                    s.active_tag_id = None;
                });
                crate::state::persist_in_background(self.state.clone(), cx);
                cx.notify();
                true
            }
            Some(ProjectDialogKind::Rename) => {
                self.rename_active_project(title, cx);
                true
            }
            None => false,
        }
    }

    pub(super) fn confirm_delete_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (pid, title) = self.state.with(|s| {
            let pid = s.active_project_id.clone();
            let title = pid
                .as_ref()
                .and_then(|id| s.repo.list_projects().into_iter().find(|p| &p.id == id))
                .map(|project| project.title)
                .unwrap_or_default();
            (pid, title)
        });
        let Some(pid) = pid else {
            return;
        };
        if pid == INBOX_PROJECT_ID {
            return;
        }
        let pane = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let cancel_pane = pane.clone();
            let delete_pane = pane.clone();
            let pid = pid.clone();
            dialog
                .title("删除项目")
                .w(px(420.))
                .child(
                    div()
                        .px_4()
                        .pb_2()
                        .text_sm()
                        .child(format!("删除「{title}」以及其中的任务？此操作不能撤销。")),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .pb_2()
                        .child(
                            Button::new("cancel-delete-project")
                                .small()
                                .label("取消")
                                .on_click(move |_, window, cx| {
                                    let _ = &cancel_pane;
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-delete-project")
                                .small()
                                .danger()
                                .label("删除")
                                .on_click(move |_, window, cx| {
                                    delete_pane
                                        .update(cx, |pane, cx| pane.delete_project(&pid, cx))
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        ),
                )
        });
    }

    pub(super) fn delete_project(&mut self, id: &str, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if s.repo.delete_project(id) && s.active_project_id.as_deref() == Some(id) {
                s.active_project_id = None;
                s.nav = AppNav::Inbox;
                s.selected_task_id = None;
            }
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }
}
