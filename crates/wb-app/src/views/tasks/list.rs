//! 任务列表行。

use super::*;

impl TasksPane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_task_row(
        task: &Task,
        child_counts: &ChildCounts,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        today: &str,
        selected: bool,
        indent: usize,
        timing: bool,
        tag_label: String,
        pending_delete: bool,
        focus_mode: bool,
        drag: Option<TaskDragRow>,
    ) -> impl IntoElement {
        let id = task.id.clone();
        let done = task.is_done;
        let title = task.title.clone();
        let is_root = task.parent_id.is_none();
        // 子任务进度由整页预计算的索引取出，不再逐行扫描全部任务。
        let (child_done, child_total) = child_counts.get(id.as_str()).copied().unwrap_or((0, 0));
        let overdue = task_is_overdue(task, today);
        let plan = format_plan_chip(task, today).unwrap_or_default();
        let deadline = format_deadline_chip(task, today).unwrap_or_default();
        let remind = format_remind_chip(task, today).unwrap_or_default();
        let spent = format_spent_label(task.time_spent);
        let repeat = {
            let label = task_repeat_label(task);
            if label == "不重复" {
                String::new()
            } else if task.completion_log.is_empty() {
                label
            } else {
                format!("{label} · 已做 {} 次", task.completion_log.len())
            }
        };
        let has_notes = !task.notes.trim().is_empty();
        let show_meta = !focus_mode || selected;
        let show_actions = selected || pending_delete;
        let row = h_flex()
            .id(SharedString::from(format!("task-{}", id)))
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .py_1p5()
            .pl(px(8. + indent as f32 * 18.))
            .rounded(radius)
            .when(selected, |row| row.bg(accent.opacity(0.45)))
            .when(!selected && overdue, |row| row.bg(accent.opacity(0.12)))
            .hover(move |s| s.bg(accent.opacity(0.28)))
            .child(
                Button::new(SharedString::from(format!("done-{id}")))
                    .ghost()
                    .xsmall()
                    .label(if done { "☑" } else { "☐" })
                    .on_click({
                        let id = id.clone();
                        let entity = entity.clone();
                        move |_, _, app| {
                            if let Some(entity) = entity.upgrade() {
                                entity.update(app, |this, cx| {
                                    this.toggle_done(&id, cx);
                                });
                            }
                        }
                    }),
            )
            .child(
                v_flex()
                    .id(SharedString::from(format!("sel-{id}")))
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_hidden()
                    .cursor_pointer()
                    .when(done, |d| d.text_color(muted))
                    .child(div().when(done, |title| title.line_through()).child(title))
                    .when(show_meta, |col| {
                        col.child(
                            h_flex()
                                .gap_1()
                                .flex_wrap()
                                .items_center()
                                .when(overdue, |row| {
                                    row.child(Tag::danger().xsmall().child("逾期"))
                                })
                                .when(!plan.is_empty(), |row| {
                                    row.child(Tag::secondary().xsmall().outline().child(plan))
                                })
                                .when(!deadline.is_empty(), |row| {
                                    row.child(Tag::warning().xsmall().outline().child(deadline))
                                })
                                .when(!remind.is_empty(), |row| {
                                    row.child(Tag::info().xsmall().outline().child(remind))
                                })
                                .when(!repeat.is_empty(), |row| {
                                    row.child(Tag::secondary().xsmall().child(repeat))
                                })
                                .when(child_total > 0, |row| {
                                    row.child(
                                        Tag::secondary()
                                            .xsmall()
                                            .child(format!("子任务 {child_done}/{child_total}")),
                                    )
                                })
                                .when(!spent.is_empty(), |row| {
                                    row.child(Tag::secondary().xsmall().outline().child(spent))
                                })
                                .when(timing, |row| {
                                    row.child(Tag::warning().xsmall().child("计时中"))
                                })
                                .when(has_notes, |row| {
                                    row.child(Tag::secondary().xsmall().outline().child("备注"))
                                })
                                .when(!tag_label.is_empty(), |row| {
                                    row.child(Tag::info().xsmall().outline().child(tag_label))
                                }),
                        )
                    })
                    .on_click({
                        let id = id.clone();
                        let entity = entity.clone();
                        move |_, window, cx| {
                            cx.stop_propagation();
                            if let Some(e) = entity.upgrade() {
                                e.update(cx, |this, cx| this.select_task(&id, window, cx));
                            }
                        }
                    }),
            )
            .when(show_actions && !done, |row| {
                row.when(child_total == 0, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("timer-{id}")))
                            .xsmall()
                            .ghost()
                            .label(if timing { "停止" } else { "计时" })
                            .on_click({
                                let id = id.clone();
                                let entity = entity.clone();
                                move |_, _, app| {
                                    if let Some(e) = entity.upgrade() {
                                        e.update(app, |this, cx| this.toggle_timer(&id, cx));
                                    }
                                }
                            }),
                    )
                })
                .when(is_root, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("sub-{id}")))
                            .xsmall()
                            .ghost()
                            .label("子任务")
                            .on_click({
                                let id = id.clone();
                                let entity = entity.clone();
                                move |_, window, app| {
                                    if let Some(e) = entity.upgrade() {
                                        e.update(app, |this, cx| {
                                            this.add_subtask(&id, window, cx);
                                        });
                                    }
                                }
                            }),
                    )
                })
            })
            .when(show_actions, |row| {
                row.child(
                    Button::new(SharedString::from(format!("del-{id}")))
                        .xsmall()
                        .ghost()
                        .danger()
                        .label(if pending_delete {
                            "确认删除"
                        } else {
                            "删除"
                        })
                        .on_click({
                            let id = id.clone();
                            let entity = entity.clone();
                            move |_, _, app| {
                                if let Some(e) = entity.upgrade() {
                                    e.update(app, |this, cx| this.delete_task(&id, cx));
                                }
                            }
                        }),
                )
            });
        let Some(spec) = drag else {
            return row;
        };
        // 拖拽：起始时按任务算，落下时只改顺序（看板列 / 今日列表）。
        let lane = spec.lane;
        let drag_title: SharedString = task.title.clone().into();
        let start_entity = entity.clone();
        let move_entity = entity.clone();
        let move_id = id.clone();
        let drop_entity = entity.clone();
        let drop_id = id.clone();
        row.when(spec.hover == Some(false), |row| {
            row.border_t_1().border_color(accent)
        })
        .when(spec.hover == Some(true), |row| {
            row.border_b_1().border_color(accent)
        })
        .on_drag(
            TaskDrag {
                id: id.clone(),
                lane,
                title: drag_title,
            },
            move |drag, _, _, app| {
                // 上一次拖拽的落点可能还留着，开始新拖拽时先清掉。
                if let Some(e) = start_entity.upgrade() {
                    e.update(app, |this, cx| {
                        if this.drag_hover.take().is_some() {
                            cx.notify();
                        }
                    });
                }
                app.new(|_| TaskDragGhost {
                    title: drag.title.clone(),
                })
            },
        )
        .on_drag_move::<TaskDrag>(move |event, _, app| {
            if !event.bounds.contains(&event.event.position) {
                return;
            }
            // 指针过中线就插到下面，否则插到上面。
            let after = event.event.position.y > event.bounds.center().y;
            if let Some(e) = move_entity.upgrade() {
                e.update(app, |this, cx| this.set_drag_hover(&move_id, after, cx));
            }
        })
        .on_drop::<TaskDrag>(move |drag, _, app| {
            if let Some(e) = drop_entity.upgrade() {
                e.update(app, |this, cx| {
                    let after = this
                        .drag_hover
                        .as_ref()
                        .is_some_and(|(id, after)| id == &drop_id && *after);
                    this.drop_task(drag, &drop_id, lane, after, cx);
                });
            }
        })
    }
}
