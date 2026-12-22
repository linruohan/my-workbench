//! 任务页标题、计数与视图切换。

use super::*;

impl TasksPane {
    pub(super) fn mode_button(
        &self,
        id: &'static str,
        label: &'static str,
        mode: TasksMode,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .label(label)
            .selected(self.mode == mode)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.mode = mode;
                cx.notify();
            }))
    }

    /// Title stays on one line so the view buttons beside it are not pushed off.
    /// 前面加一根 3px 强调色竖条，作为 Hadron 风格的页面标识。
    pub(super) fn header_title(&self, title: String, accent: Hsla) -> impl IntoElement {
        h_flex()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(div().w(px(3.)).h(px(18.)).rounded_full().bg(accent))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_xl()
                    .font_bold()
                    .child(title),
            )
    }

    /// Title, count, and view switcher that used to sit under the page bar.
    /// The shell draws this in the top bar so the name is not shown twice.
    pub fn chrome_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.state.with(|s| s.nav) == AppNav::Tags {
            let count = self.state.with(|s| s.repo.tag_count());
            return h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(self.header_title("标签".into(), cx.theme().primary))
                .child(Tag::secondary().small().child(format!("{count} 项")))
                .into_any_element();
        }
        let (title, tasks, _) = self.filtered_tasks();
        let show_archive = self.state.with(|s| {
            s.nav == AppNav::Projects
                && s.active_project_id
                    .as_deref()
                    .is_some_and(|id| id != INBOX_PROJECT_ID)
        });
        if show_archive {
            return h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .overflow_x_scrollbar()
                .child(self.header_title(title, cx.theme().primary))
                .child(div().flex_1())
                .child(
                    Button::new("project-new-task")
                        .small()
                        .icon(IconName::Plus)
                        .tooltip("新建任务")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_task_dialog(None, window, cx);
                        })),
                )
                .child(self.mode_switcher(cx))
                .child({
                    let entity = cx.weak_entity();
                    Button::new("project-more")
                        .small()
                        .ghost()
                        .icon(IconName::Ellipsis)
                        .tooltip("项目操作")
                        .dropdown_menu(move |menu, _, _| {
                            let rename = entity.clone();
                            let archive = entity.clone();
                            let delete = entity.clone();
                            menu.item(PopupMenuItem::new("重命名").on_click(
                                move |_, window, app| {
                                    if let Some(view) = rename.upgrade() {
                                        view.update(app, |this, cx| {
                                            this.open_rename_dialog(window, cx);
                                        });
                                    }
                                },
                            ))
                            .item(PopupMenuItem::new("归档").on_click(move |_, _, app| {
                                if let Some(view) = archive.upgrade() {
                                    view.update(app, |this, cx| this.archive_active_project(cx));
                                }
                            }))
                            .item(
                                PopupMenuItem::new("删除").on_click(move |_, window, app| {
                                    if let Some(view) = delete.upgrade() {
                                        view.update(app, |this, cx| {
                                            this.confirm_delete_project(window, cx);
                                        });
                                    }
                                }),
                            )
                        })
                })
                .into_any_element();
        }

        let visible_count = tasks.iter().filter(|(_, depth)| *depth == 0).count();
        self.ensure_task_cache();
        let overdue = self.task_stats.overdue;
        h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .overflow_x_scrollbar()
            .child(self.header_title(title, cx.theme().primary))
            .child(
                Tag::secondary()
                    .small()
                    .child(format!("{visible_count} 项")),
            )
            .when(overdue > 0, |row| {
                row.child(Tag::danger().small().child(format!("逾期 {overdue}")))
            })
            .child(div().flex_1())
            .child(self.mode_switcher(cx))
            .into_any_element()
    }

    fn mode_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_none()
            .items_center()
            .gap_1()
            .p_0p5()
            .rounded_md()
            .border_1()
            .border_color(style::hairline(cx))
            .bg(style::card(cx))
            .child(self.mode_button("mode-list", "列表", TasksMode::List, cx))
            .child(self.mode_button("mode-board", "看板", TasksMode::Board, cx))
            .child(self.mode_button("mode-calendar", "日历", TasksMode::Calendar, cx))
            .child(
                self.mode_button("mode-schedule", "日程", TasksMode::Schedule, cx)
                    .tooltip("时间表"),
            )
            .child(self.mode_button("mode-stats", "统计", TasksMode::Stats, cx))
    }
}
