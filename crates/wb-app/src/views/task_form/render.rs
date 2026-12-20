//! 任务表单渲染。

use super::*;

impl Render for TaskForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = cx.weak_entity();
        let muted = cx.theme().muted_foreground;
        let border = style::hairline(cx);
        let radius = cx.theme().radius;
        let project_label = self.project_label();
        let status_label = self.status.label();
        let tag_label = self.tag_label();
        let repeat_label = self.repeat_label();
        let status = self.status;
        let plan_remind = self.plan_remind;
        let deadline_remind = self.deadline_remind;
        let repeat = self.repeat;
        let project_id = self.project_id.clone();
        let tag_ids = self.tag_ids.clone();
        let bound_tags = self.bound_tags();
        let subtasks = self.subtask_rows();
        let danger = cx.theme().danger;

        v_flex()
            .w_full()
            .gap_3()
            .px_4()
            .pb_2()
            .child(Input::new(&self.title).w_full())
            .child(Input::new(&self.notes).w_full())
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_end()
                    .child(field(
                        "项目",
                        muted,
                        project_menu(form.clone(), project_id, project_label),
                    ))
                    .child(field(
                        "状态",
                        muted,
                        status_menu(form.clone(), status, status_label),
                    ))
                    .child(field(
                        "标签",
                        muted,
                        tag_menu(form.clone(), tag_ids, tag_label),
                    )),
            )
            .child({
                let form = form.clone();
                v_flex()
                    .w_full()
                    .gap_1()
                    .when(!bound_tags.is_empty(), |col| {
                        let form = form.clone();
                        col.child(
                            h_flex().w_full().gap_1().flex_wrap().children(
                                bound_tags
                                    .into_iter()
                                    .map(|(id, title)| tag_chip(form.clone(), id, title, danger)),
                            ),
                        )
                    })
                    .child(
                        // 单行输入会把 Enter 冒泡成对话框的 Confirm。吃掉确认，窗口才不会被回车关掉。
                        div()
                            .id("task-tag-field")
                            .w_full()
                            .on_action(|_: &Confirm, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(Input::new(&self.tag_input).w_full().small()),
                    )
            })
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_end()
                    .child(field(
                        "开始",
                        muted,
                        DatePicker::new(&self.start)
                            .small()
                            .w_full()
                            .cleanable(true)
                            .placeholder("选择开始时间"),
                    ))
                    .child(field(
                        "截止",
                        muted,
                        DatePicker::new(&self.deadline)
                            .small()
                            .w_full()
                            .cleanable(true)
                            .placeholder("选择截止时间"),
                    )),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_end()
                    .child(field(
                        "计划提醒",
                        muted,
                        remind_menu(form.clone(), "task-plan-remind", plan_remind, true),
                    ))
                    .child(field(
                        "截止提醒",
                        muted,
                        remind_menu(form.clone(), "task-deadline-remind", deadline_remind, false),
                    )),
            )
            .child(
                Button::new("task-repeat-toggle")
                    .small()
                    .ghost()
                    .label(repeat_label)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_repeat(cx))),
            )
            .when(self.repeat_open, |col| {
                let form = form.clone();
                col.child(
                    h_flex().gap_1().flex_wrap().children(
                        [
                            (None, "无"),
                            (Some(TimedSchedulePreset::Daily), "每天"),
                            (Some(TimedSchedulePreset::Weekdays), "工作日"),
                            (Some(TimedSchedulePreset::Weekly), "每周"),
                            (Some(TimedSchedulePreset::Monthly), "每月"),
                        ]
                        .into_iter()
                        .map(|(preset, label)| {
                            let active = repeat == preset;
                            let form = form.clone();
                            Button::new(SharedString::from(format!("task-repeat-{label}")))
                                .xsmall()
                                .when(active, |button| button.primary())
                                .when(!active, |button| button.ghost())
                                .label(label)
                                .on_click(move |_, _, cx| {
                                    form.update(cx, |form, cx| form.set_repeat(preset, cx)).ok();
                                })
                        }),
                    ),
                )
            })
            .child(Input::new(&self.subtask).w_full())
            .when(!subtasks.is_empty(), |col| {
                col.child(v_flex().gap_1().children(subtasks.into_iter().map(|title| {
                    div()
                        .px_2()
                        .py_1()
                        .text_sm()
                        .rounded(radius)
                        .border_1()
                        .border_color(border)
                        .child(title)
                })))
            })
    }
}
