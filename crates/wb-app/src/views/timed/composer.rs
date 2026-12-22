//! 定时任务新建 / 编辑弹窗。

use super::*;

impl TimedPane {
    pub(super) fn present_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.composer_open {
            return;
        }
        self.composer_open = true;
        let title_input = self.title.clone();
        let command_input = self.command.clone();
        let every_input = self.custom_every.clone();
        let at_input = self.custom_at.clone();
        let end_input = self.custom_end.clone();
        let end_at_input = self.custom_end_at.clone();
        let once_input = self.once_day.clone();
        let pane = cx.weak_entity();
        let focus_once = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            if focus_once.replace(false) {
                title_input.update(cx, |input, cx| input.focus(window, cx));
            }
            let (editing, pick, unit, end_limited) = pane
                .read_with(cx, |this, _| {
                    (
                        this.editing_id.is_some(),
                        this.pick,
                        this.custom_unit,
                        this.end_limited,
                    )
                })
                .unwrap_or((
                    false,
                    SchedulePick::Preset(TimedSchedulePreset::Daily),
                    TimedIntervalUnit::Day,
                    false,
                ));
            let heading = if editing {
                "编辑定时任务"
            } else {
                "添加定时任务"
            };
            let confirm = if editing { "保存" } else { "创建" };
            let show_once = matches!(pick, SchedulePick::Once);
            let show_custom = matches!(pick, SchedulePick::Custom);
            let show_preset_clock = matches!(
                pick,
                SchedulePick::Preset(
                    TimedSchedulePreset::Daily
                        | TimedSchedulePreset::Weekdays
                        | TimedSchedulePreset::Weekly
                        | TimedSchedulePreset::Monthly
                )
            );
            let show_custom_clock =
                show_custom && !matches!(unit, TimedIntervalUnit::Minute | TimedIntervalUnit::Hour);
            let save_pane = pane.clone();
            let cancel_pane = pane.clone();
            dialog
                .title(heading)
                .w(px(600.))
                .on_cancel({
                    let cancel_pane = cancel_pane.clone();
                    move |_, _, cx| {
                        cancel_pane
                            .update(cx, |pane, cx| pane.dismiss_composer(cx))
                            .ok();
                        true
                    }
                })
                .child(
                    v_flex()
                        .w_full()
                        .gap_3()
                        .px_4()
                        .pb_2()
                        .child(Input::new(&title_input).cleanable(true))
                        .child(Input::new(&command_input).cleanable(true))
                        .child(
                            div()
                                .text_xs()
                                .child("有指令时会写进当前工作区正在看的会话，并切到那条对话。"),
                        )
                        .child(div().text_xs().font_bold().child("计划"))
                        .child(
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .children(preset_choices(pick, pane.clone()))
                                .child(
                                    paint_choice(
                                        Button::new("pick-once").small().label("一次性"),
                                        matches!(pick, SchedulePick::Once),
                                    )
                                    .on_click({
                                        let pane = pane.clone();
                                        move |_, _, cx| {
                                            pane.update(cx, |this, cx| {
                                                this.pick = SchedulePick::Once;
                                                cx.notify();
                                            })
                                            .ok();
                                        }
                                    }),
                                )
                                .child(
                                    paint_choice(
                                        Button::new("pick-custom").small().label("自定义"),
                                        show_custom,
                                    )
                                    .on_click({
                                        let pane = pane.clone();
                                        move |_, _, cx| {
                                            pane.update(cx, |this, cx| {
                                                this.pick = SchedulePick::Custom;
                                                cx.notify();
                                            })
                                            .ok();
                                        }
                                    }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if editing {
                                    "改完后点「保存」，才会覆盖当前计划。"
                                } else {
                                    "选好计划后点「创建」，才会添加定时任务。"
                                }),
                        )
                        .when(
                            matches!(pick, SchedulePick::Preset(TimedSchedulePreset::Hourly)),
                            |col| {
                                col.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("每小时整点重复，不用填时刻。"),
                                )
                            },
                        )
                        .when(show_once, |col| {
                            let at_input = at_input.clone();
                            col.child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .items_end()
                                    .child(
                                        v_flex()
                                            .gap_1()
                                            .child(div().text_xs().font_bold().child("日期"))
                                            .child(Input::new(&once_input).w(px(160.))),
                                    )
                                    .child(
                                        v_flex()
                                            .gap_1()
                                            .child(div().text_xs().font_bold().child("时间"))
                                            .child(Input::new(&at_input).w(px(120.))),
                                    ),
                            )
                        })
                        .when(show_preset_clock, |col| {
                            let at_input = at_input.clone();
                            col.child(
                                v_flex()
                                    .gap_1()
                                    .child(div().text_xs().font_bold().child("时间"))
                                    .child(Input::new(&at_input).w(px(120.))),
                            )
                        })
                        .when(show_custom, |col| {
                            let pane = pane.clone();
                            let at_input = at_input.clone();
                            col.child(
                                v_flex()
                                    .gap_2()
                                    .child(div().text_xs().font_bold().child("每"))
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .flex_wrap()
                                            .items_center()
                                            .child(Input::new(&every_input).w(px(72.)))
                                            .children(
                                                [
                                                    (TimedIntervalUnit::Minute, "分钟"),
                                                    (TimedIntervalUnit::Hour, "小时"),
                                                    (TimedIntervalUnit::Day, "日"),
                                                    (TimedIntervalUnit::Month, "月"),
                                                    (TimedIntervalUnit::Week, "周"),
                                                    (TimedIntervalUnit::Year, "年"),
                                                ]
                                                .into_iter()
                                                .map(|(item, label)| {
                                                    let selected = unit == item;
                                                    paint_choice(
                                                        Button::new(SharedString::from(format!(
                                                            "unit-{label}"
                                                        )))
                                                        .xsmall()
                                                        .label(label),
                                                        selected,
                                                    )
                                                    .on_click({
                                                        let pane = pane.clone();
                                                        move |_, _, cx| {
                                                            pane.update(cx, |this, cx| {
                                                                this.custom_unit = item;
                                                                cx.notify();
                                                            })
                                                            .ok();
                                                        }
                                                    })
                                                }),
                                            ),
                                    )
                                    .when(
                                        matches!(
                                            unit,
                                            TimedIntervalUnit::Minute | TimedIntervalUnit::Hour
                                        ),
                                        |form| {
                                            form.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child("分钟和小时从现在起按间隔重复。"),
                                            )
                                        },
                                    )
                                    .when(show_custom_clock, |form| {
                                        form.child(
                                            v_flex()
                                                .gap_1()
                                                .child(div().text_xs().font_bold().child("时间"))
                                                .child(Input::new(&at_input).w(px(120.))),
                                        )
                                    })
                                    .child(div().text_xs().font_bold().child("终止日期和时间"))
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .flex_wrap()
                                            .child(
                                                paint_choice(
                                                    Button::new("end-never").small().label("从不"),
                                                    !end_limited,
                                                )
                                                .on_click({
                                                    let pane = pane.clone();
                                                    move |_, _, cx| {
                                                        pane.update(cx, |this, cx| {
                                                            this.end_limited = false;
                                                            cx.notify();
                                                        })
                                                        .ok();
                                                    }
                                                }),
                                            )
                                            .child(
                                                paint_choice(
                                                    Button::new("end-on")
                                                        .small()
                                                        .label("选择日期和时间"),
                                                    end_limited,
                                                )
                                                .on_click({
                                                    let pane = pane.clone();
                                                    let end_input = end_input.clone();
                                                    let end_at_input = end_at_input.clone();
                                                    move |_, window, cx| {
                                                        pane.update(cx, |this, cx| {
                                                            this.end_limited = true;
                                                            cx.notify();
                                                        })
                                                        .ok();
                                                        if end_input
                                                            .read(cx)
                                                            .value()
                                                            .trim()
                                                            .is_empty()
                                                        {
                                                            Self::set_input(
                                                                &end_input,
                                                                format_local_day(now_ms()),
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                        if end_at_input
                                                            .read(cx)
                                                            .value()
                                                            .trim()
                                                            .is_empty()
                                                        {
                                                            Self::set_input(
                                                                &end_at_input,
                                                                "18:00".into(),
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                    }
                                                }),
                                            ),
                                    )
                                    .when(end_limited, |form| {
                                        form.child(
                                            h_flex()
                                                .gap_2()
                                                .flex_wrap()
                                                .items_center()
                                                .child(Input::new(&end_input).w(px(180.)))
                                                .child(Input::new(&end_at_input).w(px(140.))),
                                        )
                                    }),
                            )
                        }),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .pb_2()
                        .child(
                            Button::new("cancel-timed-composer")
                                .small()
                                .outline()
                                .label("取消")
                                .on_click({
                                    let cancel_pane = cancel_pane.clone();
                                    move |_, window, cx| {
                                        cancel_pane
                                            .update(cx, |pane, cx| pane.dismiss_composer(cx))
                                            .ok();
                                        window.close_dialog(cx);
                                    }
                                }),
                        )
                        .child(
                            Button::new("save-timed-composer")
                                .small()
                                .primary()
                                .label(confirm)
                                .on_click(move |_, window, cx| {
                                    let saved = save_pane
                                        .update(cx, |pane, cx| pane.commit_composer(cx))
                                        .unwrap_or(false);
                                    if saved {
                                        window.close_dialog(cx);
                                    }
                                }),
                        ),
                )
        });
    }
}
