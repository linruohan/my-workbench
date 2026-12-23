//! 定时任务详情与执行记录。

use super::*;

impl TimedPane {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::views::timed) fn render_task_detail(
        &mut self,
        cx: &mut Context<Self>,
        now: i64,
        task: TimedTask,
        pending_delete_id: Option<String>,
        detail_tab: TimedDetailTab,
        entity: WeakEntity<Self>,
        radius: Pixels,
        border: Hsla,
        muted: Hsla,
    ) -> AnyElement {
        let id = task.id.clone();
        let state = timed_run_state(&task, now);
        let sched = timed_schedule_label(task.schedule.as_ref());
        let next_label = task
            .next_run_at
            .map(|ms| format_timed_instant(ms, now))
            .unwrap_or_else(|| "无".into());
        let last_label = task
            .last_run_at
            .map(format_run_time)
            .unwrap_or_else(|| "尚未执行".into());
        let pending_delete = pending_delete_id.as_deref() == Some(id.as_str());
        let enabled = task.enabled;
        let runs = self.ensure_runs(&id);
        let entity = entity.clone();
        v_flex()
            .id("timed-detail")
            .w(px(420.))
            .h_full()
            .min_h_0()
            .min_w(px(320.))
            .gap_2()
            .p_3()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(cx.theme().background)
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_bold()
                            .whitespace_normal()
                            .child(task.title.clone()),
                    )
                    .child(status_tag(state))
                    .child(
                        Button::new("close-timed-detail")
                            .xsmall()
                            .ghost()
                            .label("关闭")
                            .on_click(cx.listener(|this, _, _, cx| this.close_task(cx))),
                    ),
            )
            .child(
                TabBar::new("timed-detail-tabs")
                    .underline()
                    .small()
                    .w_full()
                    .selected_index(detail_tab.index())
                    .child(Tab::new().label("详情"))
                    .child(Tab::new().label("历史"))
                    .on_click(cx.listener(|this, index, _, cx| {
                        this.detail_tab = TimedDetailTab::from_index(*index);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(match detail_tab {
                        TimedDetailTab::Detail => v_flex()
                            .gap_2()
                            .pt_1()
                            .child(div().text_sm().whitespace_normal().child(sched.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .whitespace_normal()
                                    .child(format!("下次 {next_label} · 上次 {last_label}")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(muted)
                                    .whitespace_normal()
                                    .child(command_preview(&task.command)),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .items_center()
                                    .child(
                                        paint_enabled(
                                            Button::new(SharedString::from(format!(
                                                "detail-toggle-{id}"
                                            )))
                                            .small(),
                                            enabled,
                                        )
                                        .on_click({
                                            let id = id.clone();
                                            let entity = entity.clone();
                                            move |_, _, app| {
                                                if let Some(view) = entity.upgrade() {
                                                    view.update(app, |this, cx| {
                                                        this.toggle_enabled(&id, cx)
                                                    });
                                                }
                                            }
                                        }),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!("detail-run-{id}")))
                                            .small()
                                            .primary()
                                            .label(
                                                if matches!(
                                                    state,
                                                    TimedRunState::Missed | TimedRunState::Due
                                                ) {
                                                    "现在补跑"
                                                } else {
                                                    "立即执行"
                                                },
                                            )
                                            .on_click({
                                                let id = id.clone();
                                                let entity = entity.clone();
                                                move |_, _, app| {
                                                    if let Some(view) = entity.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.run_now(&id, cx)
                                                        });
                                                    }
                                                }
                                            }),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "detail-edit-{id}"
                                        )))
                                        .small()
                                        .outline()
                                        .label("编辑")
                                        .on_click({
                                            let id = id.clone();
                                            let entity = entity.clone();
                                            move |_, window, app| {
                                                if let Some(view) = entity.upgrade() {
                                                    view.update(app, |this, cx| {
                                                        this.begin_edit(&id, window, cx);
                                                    });
                                                }
                                            }
                                        }),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "detail-skip-{id}"
                                        )))
                                        .small()
                                        .outline()
                                        .label("跳过本次")
                                        .on_click({
                                            let id = id.clone();
                                            let entity = entity.clone();
                                            move |_, _, app| {
                                                if let Some(view) = entity.upgrade() {
                                                    view.update(app, |this, cx| {
                                                        this.skip_once(&id, cx)
                                                    });
                                                }
                                            }
                                        }),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!("detail-del-{id}")))
                                            .small()
                                            .danger()
                                            .outline()
                                            .label(if pending_delete {
                                                "确认删除"
                                            } else {
                                                "删除"
                                            })
                                            .on_click({
                                                let id = id.clone();
                                                move |_, _, app| {
                                                    if let Some(view) = entity.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.delete(&id, cx)
                                                        });
                                                    }
                                                }
                                            }),
                                    ),
                            )
                            .into_any_element(),
                        TimedDetailTab::History => {
                            if runs.is_empty() {
                                Empty::new()
                                    .header(
                                        EmptyHeader::new()
                                            .title(EmptyTitle::new().child("还没有执行记录"))
                                            .description(
                                                EmptyDescription::new()
                                                    .child("到期执行后，结果会出现在这里。"),
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                v_flex()
                                    .gap_2()
                                    .pt_1()
                                    .children(runs.iter().map(|run| {
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .px_2()
                                            .py_1p5()
                                            .rounded(radius)
                                            .bg(style::card(cx))
                                            .child(
                                                div().text_sm().child(format_run_time(run.ran_at)),
                                            )
                                            .child(outcome_tag(run.status))
                                    }))
                                    .into_any_element()
                            }
                        }
                    }),
            )
            .into_any_element()
    }
}
