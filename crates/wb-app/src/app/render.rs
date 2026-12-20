//! 工作台主窗口：三分栏、左栏导航与通知浮层。

use super::empty::{empty_workspace_state, no_session_state, recording_chip};
use super::*;

impl Render for WorkbenchApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::frame_trace::frame_tick("app");
        // 目录选择器选完新工作区后，把激活动作延后到本帧之后执行。
        if let Some(root) = self.pending_workspace_root.take() {
            cx.defer_in(window, move |this, window, cx| {
                this.add_workspace(root, window, cx);
            });
        }
        let nav = self.state.with(|s| s.nav);
        // 设置以浮层形式打开：主区继续显示打开设置前所在的页面。
        let content_nav = if nav == AppNav::Settings {
            self.state.with(|s| s.nav_before_settings)
        } else {
            nav
        };
        let width = self
            .state
            .with(|s| clamp_sidebar_width(s.prefs.sidebar_width));
        let right_width = self
            .state
            .with(|s| clamp_right_sidebar_width(s.prefs.right_sidebar_width));
        self.refresh_nav_cache();
        let cache = self.nav_cache.as_ref().expect("nav cache");
        let today_count = cache.today_count;
        let inbox_count = cache.inbox_count;
        let palette_open = self.state.with(|s| s.palette_open);
        let notifications_open = self.state.with(|s| s.notifications_open);
        let entity = cx.weak_entity();
        let collapsed = self.collapsed;
        let ptt_held = self.ptt_held;
        let account_name = self.state.with(|s| {
            let name = s.prefs.general.display_name.trim();
            if name.is_empty() {
                "本地用户".to_string()
            } else {
                name.to_string()
            }
        });

        self.sync_workbench_nav(nav, today_count, inbox_count, &account_name, cx);

        let main_view = match content_nav {
            AppNav::Timed => self.timed.clone().into_any_element(),
            AppNav::Knowledge => self.knowledge.clone().into_any_element(),
            // Agent 主区：有工作区时是 hadron 聊天区（上方一条会话标签栏，可并行切换）；
            // 没有工作区时显示「新建工作区」空态。
            AppNav::Agent => {
                if self.workspaces.iter().all(|entry| entry.offline) {
                    empty_workspace_state(cx).into_any_element()
                } else if self.open_sessions.is_empty() {
                    no_session_state(cx).into_any_element()
                } else {
                    let tabs: Vec<(String, bool)> = self
                        .open_sessions
                        .iter()
                        .enumerate()
                        .map(|(index, session)| {
                            (session.label.clone(), Some(index) == self.active_session)
                        })
                        .collect();
                    let tab_bar = crate::session_tabs::session_tab_bar(&tabs, cx);
                    let chat = self.active_session_chamber().map(|chamber| {
                        chamber.update(cx, |chamber, cx| {
                            chamber.render_chat_surface(window, cx).into_any_element()
                        })
                    });
                    v_flex()
                        .size_full()
                        .child(tab_bar)
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .when_some(chat, |col, chat| col.child(chat)),
                        )
                        .into_any_element()
                }
            }
            _ => self.tasks.clone().into_any_element(),
        };

        div()
            .id("workbench-root")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(style::canvas(cx))
            .child(style::field_wash(cx))
            .track_focus(&cx.focus_handle())
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| {
                this.open_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Escape, _, cx| {
                if !this.dismiss_host_overlay(cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &FocusCapture, window, cx| {
                let nav = this.state.with(|s| s.nav);
                match nav {
                    AppNav::Agent => {
                        this.focus_chat(window, cx);
                    }
                    AppNav::Today
                    | AppNav::Inbox
                    | AppNav::Done
                    | AppNav::Planner
                    | AppNav::Projects
                    | AppNav::Tags => {
                        this.tasks
                            .update(cx, |tasks, cx| tasks.focus_capture(window, cx));
                    }
                    _ => {
                        this.set_nav(AppNav::Today, cx);
                        this.tasks
                            .update(cx, |tasks, cx| tasks.focus_capture(window, cx));
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &EditLastMessage, window, cx| {
                // hadron 输入框没有「编辑上一条」语义，退化为聚焦输入框。
                this.focus_chat(window, cx);
            }))
            .child(
                v_flex()
                    .size_full()
                    .child(workbench_title_bar(
                        self.state.clone(),
                        cx.weak_entity(),
                        collapsed,
                        cx,
                    ))
                    .child(
                        div()
                            .h(px(1.))
                            .w_full()
                            .flex()
                            .justify_center()
                            .bg(style::hairline(cx))
                            .child(
                                div()
                                    .h_full()
                                    .w(px(220.))
                                    .bg(cx.theme().primary.opacity(0.35)),
                            ),
                    )
                    .child(div().flex_1().min_h_0().p_1().child({
                        // 左栏由 hadron 渲染：同一套深色皮肤，内容由上面的 nav_groups 驱动。
                        let sidebar = self.chamber.update(cx, |chamber, cx| {
                            chamber
                                .render_sidebar_surface(collapsed, cx)
                                .into_any_element()
                        });
                        // 设置浮层打开时，主区按“打开前的页面”决定页头。
                        let hide_page_bar =
                            matches!(content_nav, AppNav::Knowledge | AppNav::Agent);
                        let page_header = if hide_page_bar {
                            None
                        } else if content_nav == AppNav::Timed {
                            Some(self.timed.update(cx, |pane, cx| pane.chrome_header(cx)))
                        } else {
                            Some(self.tasks.update(cx, |pane, cx| pane.chrome_header(cx)))
                        };
                        let recording_bg = cx.theme().danger;
                        let recording_fg = cx.theme().danger_foreground;
                        let panel_radius = style::panel_radius(cx);
                        let panel_border = style::hairline(cx);
                        let main = v_flex()
                            .relative()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .overflow_hidden()
                            .rounded(panel_radius)
                            .border_1()
                            .border_color(panel_border)
                            .bg(style::panel(cx))
                            .when_some(page_header, |col, header| {
                                col.child(
                                    h_flex()
                                        .min_h(px(44.))
                                        .px_3()
                                        .py_1()
                                        .items_center()
                                        .gap_2()
                                        .border_b_1()
                                        .border_color(style::hairline(cx))
                                        .child(header)
                                        .when(ptt_held, |row| {
                                            row.child(recording_chip(recording_bg, recording_fg))
                                        }),
                                )
                            })
                            // 无页头的页面（Agent / 知识库）把录音提示浮在右上角：
                            // 绝对定位不参与布局，录音时不会把聊天区挤下去。
                            .when(hide_page_bar && ptt_held, |col| {
                                col.child(
                                    div()
                                        .absolute()
                                        .top(px(6.))
                                        .right(px(10.))
                                        .child(recording_chip(recording_bg, recording_fg)),
                                )
                            })
                            .child(div().flex_1().min_h_0().child(main_view));

                        let entity = entity.clone();
                        let right_collapsed = self.right_collapsed;
                        let show_right = content_nav == AppNav::Agent;
                        // 右侧栏内容：展开态是 hadron 右栏（终端/文件/Git/Mission/可视化），
                        // 收起态只留一条窄条与展开按钮，保证随时能收放。
                        let rail_panel = if !show_right {
                            div().into_any_element()
                        } else if right_collapsed {
                            v_flex()
                                .size_full()
                                .items_center()
                                .pt_2()
                                .child(
                                    Button::new("rail-expand")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::PanelRightOpen)
                                        .tooltip("展开检查器")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_right_collapsed(false, window, cx)
                                        })),
                                )
                                .into_any_element()
                        } else {
                            // 右栏（终端/文件/Git/任务）跟着前台会话走，各会话互不干扰。
                            let rail_chamber = self
                                .active_session_chamber()
                                .unwrap_or_else(|| self.chamber.clone());
                            let rail = rail_chamber.update(cx, |chamber, cx| {
                                chamber.render_rail_surface(cx).into_any_element()
                            });
                            v_flex()
                                .size_full()
                                .child(
                                    h_flex()
                                        .h(px(34.))
                                        .px_2()
                                        .items_center()
                                        .gap_2()
                                        .border_b_1()
                                        .border_color(panel_border)
                                        .child(div().text_xs().child("检查器"))
                                        .child(div().flex_1())
                                        .child(
                                            Button::new("rail-collapse")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::PanelRightClose)
                                                .tooltip("收起检查器")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.set_right_collapsed(true, window, cx)
                                                })),
                                        ),
                                )
                                .child(div().flex_1().min_h_0().child(rail))
                                .into_any_element()
                        };
                        let left_width = if collapsed { 48.0 } else { width };
                        let left_range = if collapsed {
                            px(48.)..px(48.)
                        } else {
                            px(SIDEBAR_WIDTH_MIN)..px(SIDEBAR_WIDTH_MAX)
                        };
                        div()
                            .size_full()
                            .child(
                                h_resizable("wb-layout")
                                    .with_state(&self.sidebar_panels)
                                    .on_resize(move |state, _, app| {
                                        let sizes = state.read(app).sizes().clone();
                                        let left = sizes.first().copied().map(f32::from);
                                        let right = sizes.get(2).copied().map(f32::from);
                                        if let Some(e) = entity.upgrade() {
                                            e.update(app, |this, cx| {
                                                if let Some(w) = left {
                                                    if !this.collapsed {
                                                        this.set_sidebar_width(w, cx);
                                                    }
                                                }
                                                if let Some(w) = right {
                                                    if !this.right_collapsed {
                                                        this.set_right_sidebar_width(w, cx);
                                                    }
                                                }
                                            });
                                        }
                                    })
                                    .child(
                                        resizable_panel()
                                            .size(px(left_width))
                                            .size_range(left_range)
                                            .fixed()
                                            .child(
                                                div().size_full().p_0p5().child(
                                                    div()
                                                        .size_full()
                                                        .overflow_hidden()
                                                        .rounded(panel_radius)
                                                        .border_1()
                                                        .border_color(panel_border)
                                                        .child(sidebar),
                                                ),
                                            ),
                                    )
                                    .child(
                                        resizable_panel()
                                            .child(div().size_full().p_0p5().child(main)),
                                    )
                                    .when(show_right, move |row| {
                                        let right_size =
                                            if right_collapsed { 36.0 } else { right_width };
                                        let right_range = if right_collapsed {
                                            px(36.)..px(36.)
                                        } else {
                                            px(RIGHT_SIDEBAR_WIDTH_MIN)..px(RIGHT_SIDEBAR_WIDTH_MAX)
                                        };
                                        row.child(
                                            resizable_panel()
                                                .size(px(right_size))
                                                .size_range(right_range)
                                                .fixed()
                                                .child(
                                                    div().size_full().p_0p5().child(
                                                        div()
                                                            .size_full()
                                                            .overflow_hidden()
                                                            .rounded(panel_radius)
                                                            .border_1()
                                                            .border_color(panel_border)
                                                            .child(rail_panel),
                                                    ),
                                                ),
                                        )
                                    }),
                            )
                            .into_any_element()
                    })),
            )
            .child(self.render_host_overlays(
                window,
                nav,
                palette_open,
                notifications_open,
                entity.clone(),
                cx,
            ))
    }
}

impl WorkbenchApp {
    /// 按仓库修订号与当天日期刷新左栏计数和项目名。
    fn refresh_nav_cache(&mut self) {
        let today = self.state.today();
        let revision = self.state.with(|s| s.repo.data_revision());
        let cache_hit = self
            .nav_cache
            .as_ref()
            .is_some_and(|cache| cache.revision == revision && cache.today == today);
        if cache_hit {
            return;
        }
        let (today_count, inbox_count, projects) = self.state.with(|s| {
            let mut today_count = 0usize;
            let mut inbox_count = 0usize;
            for task in s.repo.tasks() {
                if task.parent_id.is_some() {
                    continue;
                }
                if is_today_member(task, &today) {
                    today_count += 1;
                }
                if !task.is_done && task.project_id == INBOX_PROJECT_ID {
                    inbox_count += 1;
                }
            }
            let projects = s
                .repo
                .list_projects()
                .into_iter()
                .filter(|project| project.id != INBOX_PROJECT_ID && !project.is_archived)
                .map(|project| (project.id, project.title))
                .collect();
            (today_count, inbox_count, projects)
        });
        self.nav_cache = Some(NavCache {
            revision,
            today,
            today_count,
            inbox_count,
            projects,
        });
    }
}
