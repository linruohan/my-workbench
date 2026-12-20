//! 任务时间表与日历芯片。

use super::*;

impl TasksPane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_schedule_body(
        &self,
        tasks: &[(Task, usize)],
        today: &str,
        selected_id: &Option<String>,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        border: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let day = self.schedule_view_day();
        let is_today = day == today;
        let weekday = weekday_cn_short(&day);
        let roots: Vec<Task> = tasks
            .iter()
            .filter(|(_, d)| *d == 0)
            .map(|(t, _)| t.clone())
            .collect();
        let pool: Vec<Task> = if roots
            .iter()
            .any(|t| t.due_day.is_some() || t.due_with_time.is_some())
        {
            roots
        } else {
            select_planner_tasks(&self.task_cache)
                .into_iter()
                .filter(|t| t.parent_id.is_none())
                .cloned()
                .collect()
        };
        let (all_day, hours) = bucket_tasks_for_day_schedule(&pool, &day);
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(
            v_flex()
                .gap_1()
                .p_2()
                .rounded(radius)
                .border_1()
                .border_color(border)
                .child(
                    div()
                        .text_xs()
                        .font_bold()
                        .text_color(muted)
                        .child(format!("全天 · {}", all_day.len())),
                )
                .children(all_day.into_iter().map(|task| {
                    let selected = selected_id.as_deref() == Some(task.id.as_str());
                    Self::render_calendar_chip(
                        task,
                        entity.clone(),
                        radius,
                        muted,
                        accent,
                        border,
                        selected,
                    )
                    .into_any_element()
                }))
                .into_any_element(),
        );
        for (hour, hour_tasks) in hours {
            let label = format!("{hour:02}:00");
            let chips: Vec<_> = hour_tasks
                .into_iter()
                .map(|task| {
                    let selected = selected_id.as_deref() == Some(task.id.as_str());
                    Self::render_calendar_chip(
                        task,
                        entity.clone(),
                        radius,
                        muted,
                        accent,
                        border,
                        selected,
                    )
                    .into_any_element()
                })
                .collect();
            let count = chips.len();
            let day_for_click = day.clone();
            rows.push(
                h_flex()
                    .id(SharedString::from(format!("sched-h-{hour}")))
                    .w_full()
                    .gap_2()
                    .items_start()
                    .p_2()
                    .rounded(radius)
                    .border_1()
                    .border_color(border)
                    .hover(|s| s.bg(accent.opacity(0.25)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.schedule_selected_at_hour(&day_for_click, hour, cx);
                    }))
                    .child(
                        div()
                            .w(px(56.))
                            .text_xs()
                            .font_bold()
                            .text_color(muted)
                            .child(label),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .when(count == 0, |col| {
                                col.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .child("点击：把选中任务排到此时刻"),
                                )
                            })
                            .children(chips),
                    )
                    .into_any_element(),
            );
        }
        let day_label = if is_today {
            format!("今天 · 周{weekday} · {day}")
        } else {
            format!("周{weekday} · {day}")
        };
        v_flex()
            .gap_2()
            .flex_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Button::new("sched-prev").xsmall().label("前一天").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.schedule_day_offset -= 1;
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("sched-today")
                            .xsmall()
                            .label("今天")
                            .selected(is_today)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.schedule_day_offset = 0;
                                cx.notify();
                            })),
                    )
                    .child(Button::new("sched-next").xsmall().label("后一天").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.schedule_day_offset += 1;
                            cx.notify();
                        }),
                    ))
                    .child(div().text_sm().font_bold().child(day_label))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("06:00–22:00 · 先选任务再点时刻"),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .flex_1()
                    .overflow_y_scrollbar()
                    .children(rows),
            )
            .into_any_element()
    }

    pub(super) fn render_calendar_chip(
        task: Task,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        border: Hsla,
        selected: bool,
    ) -> impl IntoElement {
        let id = task.id.clone();
        let title = task.title.clone();
        let time_label = task
            .due_with_time
            .map(|ms| {
                let (h, m) = wb_domain::local_hour_minute(ms);
                format!("{h:02}:{m:02}")
            })
            .unwrap_or_default();
        v_flex()
            .id(SharedString::from(format!("cal-chip-{id}")))
            .w_full()
            .gap_0p5()
            .p_1p5()
            .rounded(radius)
            .border_1()
            .border_color(if selected { accent } else { border })
            .when(selected, |el| el.bg(accent.opacity(0.55)))
            .hover(move |s| s.bg(accent.opacity(0.4)))
            .cursor_pointer()
            .on_click({
                let entity = entity.clone();
                let id = id.clone();
                move |_, window, app| {
                    app.stop_propagation();
                    if let Some(e) = entity.upgrade() {
                        e.update(app, |this, cx| this.select_task(&id, window, cx));
                    }
                }
            })
            .child(div().text_xs().font_bold().child(title))
            .when(!time_label.is_empty(), |col| {
                col.child(div().text_xs().text_color(muted).child(time_label))
            })
    }
}
