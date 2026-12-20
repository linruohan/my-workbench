//! 任务页渲染：列表、看板、计划与统计。

use super::*;

impl Render for TasksPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (_, task_rows, list_rows) = self.filtered_tasks();
        let entity = cx.weak_entity();
        let today = self.state.today();
        let stats = self.task_stats.clone();
        let radius = style::card_radius(cx);
        let border = style::hairline(cx);
        let muted = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let (focus_mode, proactive, nav) = self.state.with(|s| {
            (
                s.prefs.general.interface_mode == "focus",
                s.prefs.general.proactive_suggestions && s.prefs.general.interface_mode != "focus",
                s.nav,
            )
        });
        let suggestions: Vec<Task> = if proactive && nav == AppNav::Today {
            // 已展示的 id 先入集合：旧写法对每个候选都把整页行扫一遍。
            let shown_ids: std::collections::HashSet<&str> = task_rows
                .iter()
                .map(|(shown, _)| shown.id.as_str())
                .collect();
            self.task_cache
                .iter()
                .filter(|t| {
                    t.parent_id.is_none()
                        && !t.is_done
                        && t.due_day.is_none()
                        && t.due_with_time.is_none()
                        && !shown_ids.contains(t.id.as_str())
                })
                .take(5)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let selected_id = self.state.with(|s| s.selected_task_id.clone());
        let active_timer_id = self
            .state
            .with(|s| s.active_timer.as_ref().map(|(id, _)| id.clone()));

        let show_archive = self.state.with(|s| {
            s.nav == AppNav::Projects
                && s.active_project_id
                    .as_deref()
                    .is_some_and(|id| id != INBOX_PROJECT_ID)
        });
        if show_archive {
            self.sync_project_title(window, cx);
        }
        let tasks_view_owned;
        let tasks: &[(Task, usize)] = if show_archive {
            let query = self.task_query.read(cx).value().to_string();
            if query.trim().is_empty() {
                task_rows.as_slice()
            } else {
                tasks_view_owned = filter_task_rows(task_rows.as_slice(), &query);
                &tasks_view_owned
            }
        } else {
            task_rows.as_slice()
        };
        if show_archive && self.mode == TasksMode::Schedule {
            self.mode = TasksMode::List;
        }

        let body = if nav == AppNav::Tags {
            self.render_tag_list(radius, muted, border, accent, cx)
        } else {
            // 整页共用的子任务进度：与任务缓存一起按 revision 算好，每帧只借用。
            let child_counts = self.child_counts.clone();
            // 每行的标签也一次算完：以前每行都要单独锁一次 AppState 再扫标签表。
            let tag_index = self.tags_by_task.clone();
            match self.mode {
                TasksMode::List => {
                    let is_planner = self.state.with(|s| s.nav == AppNav::Planner);
                    if tasks.is_empty() {
                        let (title, desc) = if is_planner {
                            (
                                "计划是空的",
                                "用底部快速捕获写「今天 写报告」或「明天 10:00 开会」。",
                            )
                        } else if self.state.with(|s| s.prefs.general.show_empty_hints) {
                            (
                                "暂无任务",
                                "在底部输入一句话即可捕获，例如「明天 写周报 #工作 提前10分钟」。",
                            )
                        } else {
                            ("暂无任务", "当前列表是空的。")
                        };
                        Empty::new()
                            .header(
                                EmptyHeader::new()
                                    .title(EmptyTitle::new().child(title))
                                    .description(EmptyDescription::new().child(desc)),
                            )
                            .into_any_element()
                    } else {
                        // 虚拟列表：只构造视口内的行。之前这里把整页任务逐行拼成元素，
                        // 「已完成」页几千行时，任何一次 notify 都要重建整棵树。
                        self.sync_list_len(list_rows.len());
                        // 选中项可能来自命令面板 / 通知：换了一个选中就滚到它。
                        // 目标行可能还没测量过，第二帧按真实行高再对一次。
                        if let Some(sel) = selected_id.as_deref()
                            && self.revealed_selection.as_deref() != Some(sel)
                        {
                            if let Some(ix) = list_rows.iter().position(|row| {
                                matches!(row, TaskListRow::Task { task, .. } if task.id == sel)
                            }) {
                                self.list_state.scroll_to_reveal_item(ix);
                                cx.defer_in(window, move |this, _, _| {
                                    this.list_state.scroll_to_reveal_item(ix);
                                });
                            }
                            self.revealed_selection = Some(sel.to_string());
                        }
                        let ctx = TaskListCtx {
                            child_counts,
                            tag_index,
                            selected: selected_id,
                            timer: active_timer_id,
                            pending_delete: self.pending_delete_id.clone(),
                            today: today.clone(),
                            focus_mode,
                            // 只有「今日」有手动顺序：根任务可以拖动排序，子任务跟着父任务走。
                            drag_active: cx.has_active_drag() && nav == AppNav::Today,
                            drag_hover: self.drag_hover.clone(),
                            radius,
                            muted,
                            accent,
                        };
                        let ctx = Rc::new(ctx);
                        let rows = list_rows.clone();
                        let row_entity = entity.clone();
                        v_flex()
                            .gap_1()
                            .flex_1()
                            .min_h_0()
                            .child(gpui_kit::list(
                                self.list_state.clone(),
                                move |ix, _window, _cx| {
                                    let Some(row) = rows.get(ix) else {
                                        return div().into_any_element();
                                    };
                                    match row {
                                        TaskListRow::Header { day, count } => {
                                            let label = if *day == ctx.today {
                                                format!("今天 · {day}")
                                            } else if day.as_str() < ctx.today.as_str() {
                                                format!("逾期 · {day}")
                                            } else {
                                                day.clone()
                                            };
                                            v_flex()
                                                .pt_2()
                                                .pb_1()
                                                .child(
                                                    div()
                                                        .font_bold()
                                                        .text_sm()
                                                        .text_color(ctx.muted)
                                                        .child(format!("{label} · {count}")),
                                                )
                                                .into_any_element()
                                        }
                                        TaskListRow::Task { task, indent } => {
                                            let selected =
                                                ctx.selected.as_deref() == Some(task.id.as_str());
                                            let timing =
                                                ctx.timer.as_deref() == Some(task.id.as_str());
                                            let tag_label = ctx
                                                .tag_index
                                                .get(&task.id)
                                                .cloned()
                                                .unwrap_or_default();
                                            let pending_delete = ctx.pending_delete.as_deref()
                                                == Some(task.id.as_str());
                                            let drag = if ctx.drag_active && *indent == 0 {
                                                let hover = ctx
                                                    .drag_hover
                                                    .as_ref()
                                                    .filter(|(id, _)| id == &task.id)
                                                    .map(|(_, after)| *after);
                                                Some(TaskDragRow { lane: None, hover })
                                            } else {
                                                None
                                            };
                                            Self::render_task_row(
                                                task,
                                                &ctx.child_counts,
                                                row_entity.clone(),
                                                ctx.radius,
                                                ctx.muted,
                                                ctx.accent,
                                                &ctx.today,
                                                selected,
                                                *indent,
                                                timing,
                                                tag_label,
                                                pending_delete,
                                                ctx.focus_mode,
                                                drag,
                                            )
                                            .into_any_element()
                                        }
                                    }
                                },
                            ))
                            .into_any_element()
                    }
                }
                TasksMode::Board => self.render_board_body(
                    tasks,
                    &selected_id,
                    &active_timer_id,
                    &child_counts,
                    tag_index.as_ref(),
                    entity.clone(),
                    radius,
                    muted,
                    accent,
                    border,
                    &today,
                    focus_mode,
                    cx,
                ),
                TasksMode::Calendar => self.render_calendar_body(
                    tasks,
                    &selected_id,
                    entity.clone(),
                    radius,
                    muted,
                    accent,
                    border,
                    &today,
                    cx,
                ),
                TasksMode::Schedule => self.render_schedule_body(
                    tasks,
                    &today,
                    &selected_id,
                    entity.clone(),
                    radius,
                    muted,
                    accent,
                    border,
                    cx,
                ),
                TasksMode::Stats => self.render_stats_body(&stats, radius, muted, border, cx),
            }
        };

        v_flex()
            .size_full()
            .min_h_0()
            .gap_3()
            .p_4()
            .when(show_archive, |col| {
                col.child(Input::new(&self.task_query).cleanable(true))
            })
            .when(nav != AppNav::Tags && !suggestions.is_empty(), |col| {
                let entity = entity.clone();
                col.child(
                    v_flex()
                        .gap_2()
                        .p_3()
                        .rounded(radius)
                        .border_1()
                        .border_color(border)
                        .bg(accent.opacity(0.12))
                        .child(div().text_sm().font_bold().child("主动任务推荐"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child("未排期任务，可加入今日"),
                        )
                        .children(suggestions.into_iter().map(|task| {
                            let id = task.id.clone();
                            let title = task.title.clone();
                            let entity = entity.clone();
                            let day = today.clone();
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().text_sm().child(title))
                                .child(
                                    Button::new(SharedString::from(format!("suggest-{id}")))
                                        .xsmall()
                                        .primary()
                                        .label("加入今日")
                                        .on_click(move |_, _, app| {
                                            if let Some(e) = entity.upgrade() {
                                                e.update(app, |this, cx| {
                                                    this.schedule_day(&id, Some(day.clone()), cx);
                                                });
                                            }
                                        }),
                                )
                        })),
                )
            })
            .child(v_flex().flex_1().min_h_0().overflow_hidden().child(body))
            .when(nav != AppNav::Tags, |col| {
                col.child(Input::new(&self.capture).cleanable(true))
            })
    }
}
