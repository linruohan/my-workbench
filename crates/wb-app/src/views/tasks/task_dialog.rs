//! 任务弹窗。

use super::*;

impl TasksPane {
    pub fn open_task_dialog(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project_id = self.state.with(|s| {
            s.active_project_id
                .clone()
                .filter(|id| id != INBOX_PROJECT_ID)
                .unwrap_or_else(|| INBOX_PROJECT_ID.to_string())
        });
        self.task_form.update(cx, |form, cx| match &id {
            Some(id) => form.load_existing(id, window, cx),
            None => form.load_new(&project_id, window, cx),
        });
        self.present_task_dialog(window, cx);
    }

    pub(super) fn present_task_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.task_dialog_open {
            cx.notify();
            return;
        }
        self.task_dialog_open = true;
        let form = self.task_form.clone();
        let pane = cx.weak_entity();
        let focus_once = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            if focus_once.replace(false) {
                form.update(cx, |form, cx| form.focus_title(window, cx));
            }
            let editing = form.read(cx).is_editing();
            let subtitle = form.read(cx).subtitle(cx);
            let muted = cx.theme().muted_foreground;
            let save_form = form.clone();
            let delete_form = form.clone();
            let copy_form = form.clone();
            let save_pane = pane.clone();
            let close_pane = pane.clone();
            dialog
                .title(
                    v_flex()
                        .gap_0p5()
                        .child(if editing {
                            "编辑任务"
                        } else {
                            "新建任务"
                        })
                        .child(div().text_xs().text_color(muted).child(subtitle)),
                )
                .w(px(720.))
                .on_cancel({
                    let close_pane = close_pane.clone();
                    move |_, _, cx| {
                        close_pane
                            .update(cx, |pane, cx| {
                                pane.task_dialog_open = false;
                                cx.notify();
                            })
                            .ok();
                        true
                    }
                })
                .child(form.clone())
                .footer(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .pb_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("delete-task-dialog")
                                        .small()
                                        .label("删除")
                                        .on_click({
                                            let delete_form = delete_form.clone();
                                            let close_pane = close_pane.clone();
                                            move |_, window, cx| {
                                                let _ = delete_form
                                                    .update(cx, |form, cx| form.delete(cx));
                                                close_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.task_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                )
                                .child(
                                    Button::new("copy-task-dialog")
                                        .small()
                                        .label("复制")
                                        .on_click({
                                            let copy_form = copy_form.clone();
                                            let save_pane = save_pane.clone();
                                            move |_, _, cx| {
                                                let copied = copy_form
                                                    .update(cx, |form, cx| form.duplicate(cx));
                                                if copied {
                                                    save_pane.update(cx, |_, cx| cx.notify()).ok();
                                                }
                                            }
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("cancel-task-dialog")
                                        .small()
                                        .label("取消")
                                        .on_click({
                                            let close_pane = close_pane.clone();
                                            move |_, window, cx| {
                                                close_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.task_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                )
                                .child(
                                    Button::new("save-task-dialog")
                                        .small()
                                        .primary()
                                        .label("保存")
                                        .on_click(move |_, window, cx| {
                                            let saved =
                                                save_form.update(cx, |form, cx| form.save(cx));
                                            if saved {
                                                save_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.task_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                ),
                        ),
                )
        });
    }
}
