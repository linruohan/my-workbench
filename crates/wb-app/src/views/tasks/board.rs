//! 任务看板三列。

use super::*;

impl TasksPane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_board_body(
        &self,
        tasks: &[(Task, usize)],
        selected_id: &Option<String>,
        active_timer_id: &Option<String>,
        child_counts: &ChildCounts,
        tag_index: &std::collections::HashMap<String, String>,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        border: Hsla,
        today: &str,
        focus_mode: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 列内顺序走 `board_order`：拖过的列按手动顺序，没拖过按原顺序。
        let lanes: [(&'static str, &str, &str, u8); 3] = [
            ("active", "进行中", "已有计划日或时刻", 0),
            ("backlog", "待排期", "还没有安排到某一天", 1),
            ("done", "已完成", "重复任务会推进到下一次", 2),
        ];
        let drag_active = cx.has_active_drag();
        let drag_hover = self.drag_hover.clone();
        let columns: Vec<_> = lanes
            .into_iter()
            .map(|(lane_key, label, hint, lane)| {
                let move_id = selected_id.clone();
                let move_entity = entity.clone();
                let col: Vec<&Task> = self.lane_roots(lane_key, tasks);
                let rows: Vec<_> = col
                    .into_iter()
                    .map(|task| {
                        let selected = selected_id.as_deref() == Some(task.id.as_str());
                        let timing = active_timer_id.as_deref() == Some(task.id.as_str());
                        let tag_label = tag_index.get(&task.id).cloned().unwrap_or_default();
                        let pending_delete =
                            self.pending_delete_id.as_deref() == Some(task.id.as_str());
                        let hover = if drag_active {
                            drag_hover
                                .as_ref()
                                .filter(|(id, _)| id == &task.id)
                                .map(|(_, after)| *after)
                        } else {
                            None
                        };
                        Self::render_task_row(
                            task,
                            child_counts,
                            entity.clone(),
                            radius,
                            muted,
                            accent,
                            today,
                            selected,
                            0,
                            timing,
                            tag_label,
                            pending_delete,
                            focus_mode,
                            Some(TaskDragRow {
                                lane: Some(lane_key),
                                hover,
                            }),
                        )
                        .into_any_element()
                    })
                    .collect();
                v_flex()
                    .flex_1()
                    .gap_2()
                    .p_3()
                    .rounded(radius)
                    .border_1()
                    .border_color(border)
                    .bg(style::card(cx).opacity(0.55))
                    .overflow_y_scrollbar()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .font_bold()
                                            .child(format!("{label} · {}", rows.len())),
                                    )
                                    .child(div().text_xs().text_color(muted).child(hint)),
                            )
                            .child(
                                Button::new(SharedString::from(format!("lane-{lane}")))
                                    .xsmall()
                                    .label("移入")
                                    .disabled(move_id.is_none())
                                    .on_click(move |_, _, app| {
                                        let Some(id) = move_id.clone() else {
                                            return;
                                        };
                                        if let Some(e) = move_entity.upgrade() {
                                            e.update(app, |this, cx| {
                                                this.place_in_lane(&id, lane, cx);
                                            });
                                        }
                                    }),
                            ),
                    )
                    .children(rows)
                    .into_any_element()
            })
            .collect();
        h_flex()
            .gap_3()
            .flex_1()
            .children(columns)
            .into_any_element()
    }
}
