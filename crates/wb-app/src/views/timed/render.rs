//! 定时任务页：标题栏、列表与详情布局。

use super::*;

impl TimedPane {
    /// Title and actions that used to sit under the page bar.
    pub fn chrome_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let now = now_ms();
        let tasks = self.ensure_tasks();
        let enabled_count = tasks.iter().filter(|task| task.enabled).count();
        let attention = tasks
            .iter()
            .filter(|task| {
                matches!(
                    timed_run_state(task, now),
                    TimedRunState::Missed | TimedRunState::Due
                )
            })
            .count();
        h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(
                h_flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(3.))
                            .h(px(18.))
                            .rounded_full()
                            .bg(cx.theme().primary),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_xl()
                            .font_bold()
                            .child("定时任务"),
                    ),
            )
            .child(
                Tag::secondary()
                    .small()
                    .child(format!("启用 {enabled_count}/{}", tasks.len())),
            )
            .when(attention > 0, |row| {
                row.child(Tag::danger().small().child(format!("待处理 {attention}")))
            })
            .child(div().flex_1())
            .child(
                Button::new("add-timed-task")
                    .small()
                    .primary()
                    .icon(IconName::Plus)
                    .label("添加定时任务")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_create(window, cx);
                    })),
            )
            .into_any_element()
    }
}

impl Render for TimedPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        self.ensure_tasks();
        // 只算下标：排序依赖「到点状态」，每帧都要重排，但任务本身不必再克隆。
        let order = timed_order_indices(&self.tasks_cache, now);
        let entity = cx.weak_entity();
        let radius = style::card_radius(cx);
        let border = style::hairline(cx);
        let muted = cx.theme().muted_foreground;
        let open_id = self.open_id.clone();
        let open_task = open_id
            .as_ref()
            .and_then(|id| self.tasks_cache.iter().find(|task| &task.id == id).cloned());
        let pending_delete_id = self.pending_delete_id.clone();
        let detail_tab = self.detail_tab;

        let list = self.render_task_list(
            cx,
            now,
            &order,
            open_id.clone(),
            entity.clone(),
            radius,
            border,
            muted,
        );
        let detail = open_task.map(|task| {
            self.render_task_detail(
                cx,
                now,
                task,
                pending_delete_id.clone(),
                detail_tab,
                entity.clone(),
                radius,
                border,
                muted,
            )
        });

        v_flex().size_full().gap_3().p_4().child(
            div()
                .flex()
                .flex_row()
                .items_stretch()
                .gap_3()
                .w_full()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_y_scrollbar()
                        .child(list),
                )
                .children(detail),
        )
    }
}
