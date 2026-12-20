//! 任务日历列。

use super::*;

impl TasksPane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_calendar_body(
        &self,
        tasks: &[(Task, usize)],
        selected_id: &Option<String>,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        border: Hsla,
        today: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (skip, monday) = self.state.with(|s| {
            (
                s.prefs.planner_skip_weekends,
                s.prefs.general.week_starts_on != "sunday",
            )
        });
        let week_start = start_of_week(today, monday);
        let day_cols = planner_day_columns(&week_start, PLANNER_CALENDAR_COLUMNS, skip);
        let roots: Vec<Task> = tasks
            .iter()
            .filter(|(_, d)| *d == 0)
            .map(|(t, _)| t.clone())
            .collect();
        let (overdue, buckets) = bucket_tasks_for_calendar(&roots, &day_cols);
        let mut col_els: Vec<AnyElement> = Vec::new();
        if !overdue.is_empty() {
            let chips: Vec<_> = overdue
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
            col_els.push(
                v_flex()
                    .w(px(132.))
                    .gap_1()
                    .p_2()
                    .rounded(radius)
                    .border_1()
                    .border_color(border)
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .font_bold()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("逾期 · {}", chips.len())),
                    )
                    .children(chips)
                    .into_any_element(),
            );
        }
        for (day, day_tasks) in day_cols.iter().zip(buckets) {
            let is_today = day == today;
            let weekday = weekday_cn_short(day);
            let md = day.get(5..).unwrap_or(day.as_str()).to_string();
            let header = if is_today {
                format!("今天 · 周{weekday} · {md}")
            } else {
                format!("周{weekday} · {md}")
            };
            let chips: Vec<_> = day_tasks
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
            let day_entity = entity.clone();
            col_els.push(
                v_flex()
                    .w(px(148.))
                    .gap_1()
                    .p_2()
                    .rounded(radius)
                    .border_1()
                    .border_color(if is_today { accent } else { border })
                    .when(is_today, |col| col.bg(accent.opacity(0.12)))
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .id(SharedString::from(format!("cal-day-{day}")))
                            .cursor_pointer()
                            .font_bold()
                            .text_xs()
                            .text_color(if is_today { accent } else { muted })
                            .child(format!("{header} · {count}"))
                            .hover(|style| style.text_color(accent))
                            .on_click(move |_, _, app| {
                                if let Some(pane) = day_entity.upgrade() {
                                    pane.update(app, |this, cx| {
                                        let Some(id) =
                                            this.state.with(|s| s.selected_task_id.clone())
                                        else {
                                            return;
                                        };
                                        this.schedule_day(&id, Some(day_for_click.clone()), cx);
                                    });
                                }
                            }),
                    )
                    .when(count == 0, |col| {
                        col.child(div().text_xs().text_color(muted).child("点标题放入"))
                    })
                    .children(chips)
                    .into_any_element(),
            );
        }
        v_flex()
            .gap_2()
            .flex_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().text_color(muted).child(format!(
                        "{} 列 · 自 {today}{} · 先选任务，再点日期标题",
                        PLANNER_CALENDAR_COLUMNS,
                        if skip { " · 已跳过周末" } else { "" }
                    )))
                    .child(div().flex_1())
                    .child(
                        Button::new("cal-skip-weekends")
                            .xsmall()
                            .label(if skip { "显示周末" } else { "跳过周末" })
                            .selected(skip)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_skip_weekends(cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_1()
                    .overflow_x_scrollbar()
                    .children(col_els),
            )
            .into_any_element()
    }
}
