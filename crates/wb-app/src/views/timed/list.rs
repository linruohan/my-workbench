//! 定时任务卡片列表。

use super::*;

impl TimedPane {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::views::timed) fn render_task_list(
        &mut self,
        cx: &mut Context<Self>,
        now: i64,
        order: &[usize],
        open_id: Option<String>,
        entity: WeakEntity<Self>,
        radius: Pixels,
        border: Hsla,
        muted: Hsla,
    ) -> AnyElement {
        if self.tasks_cache.is_empty() {
            Empty::new()
                .header(
                    EmptyHeader::new()
                        .title(EmptyTitle::new().child("还没有定时任务"))
                        .description(
                            EmptyDescription::new().child(
                                "点右上角「添加定时任务」。选好计划后点创建，到期会通知你；有指令时写进当前工作区正在看的会话，并切到那条对话。",
                            ),
                        ),
                )
                .into_any_element()
        } else {
            let hover_bg = cx.theme().accent.opacity(0.16);
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_stretch()
                .content_start()
                .justify_start()
                .gap_3()
                .w_full()
                .children(order.iter().map(|&index| {
                    let task = &self.tasks_cache[index];
                    let id = task.id.clone();
                    let state = timed_run_state(task, now);
                    let sched = timed_schedule_label(task.schedule.as_ref());
                    let next_label = task
                        .next_run_at
                        .map(|ms| format_timed_instant(ms, now))
                        .unwrap_or_else(|| "无".into());
                    let preview = command_preview(&task.command);
                    let enabled = task.enabled;
                    let is_open = open_id.as_deref() == Some(id.as_str());
                    let entity = entity.clone();
                    v_flex()
                        .id(SharedString::from(format!("timed-{id}")))
                        .w(px(360.))
                        .flex_shrink_1()
                        .min_w(px(280.))
                        .gap_2()
                        .p_3()
                        .rounded(radius)
                        .border_1()
                        .border_color(if is_open {
                            cx.theme().primary
                        } else {
                            match state {
                                TimedRunState::Missed | TimedRunState::Due => cx.theme().danger,
                                TimedRunState::Soon => cx.theme().warning,
                                _ => border,
                            }
                        })
                        .bg(if is_open {
                            cx.theme().primary.opacity(0.12)
                        } else {
                            style::card(cx).opacity(0.6)
                        })
                        .when(!enabled, |card| card.opacity(0.72))
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover_bg))
                        .on_click({
                            let entity = entity.clone();
                            let id = id.clone();
                            move |_, _, app| {
                                if let Some(view) = entity.upgrade() {
                                    view.update(app, |this, cx| this.open_task(&id, cx));
                                }
                            }
                        })
                        .child(
                            h_flex()
                                .gap_2()
                                .items_start()
                                .justify_between()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_bold()
                                        .whitespace_normal()
                                        .child(task.title.clone()),
                                )
                                .child(status_tag(state)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .whitespace_normal()
                                .child(format!("{sched} · 下次 {next_label}")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .text_ellipsis()
                                .child(preview),
                        )
                        .child(
                            paint_enabled(
                                Button::new(SharedString::from(format!("toggle-{id}"))).xsmall(),
                                enabled,
                            )
                            .on_click({
                                let id = id.clone();
                                let entity = entity.clone();
                                move |_, _, app| {
                                    app.stop_propagation();
                                    if let Some(view) = entity.upgrade() {
                                        view.update(app, |this, cx| this.toggle_enabled(&id, cx));
                                    }
                                }
                            }),
                        )
                }))
                .into_any_element()
        }
    }
}
