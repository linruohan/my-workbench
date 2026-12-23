//! 宿主自己的设置树：工作台页签由本模块导航，Hadron 只提供座位与执行页。

use super::*;
use crate::views::settings::WORKBENCH_SETTINGS_TABS;

impl WorkbenchApp {
    /// 设置浮层卡片：左侧中文树 + 右侧当前页。
    pub(super) fn render_settings_shell(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // 座位、执行、环境跟正在看的会话；没有打开会话时回落到工作区壳。
        let chamber = self.session_chamber();
        let target_key = chamber.read(cx).hadron_settings_target_key();
        let workbench_tab = chamber.read(cx).hadron_workbench_tab();
        let roster = chamber.read(cx).hadron_settings_roster();
        let on_workbench = target_key == "workbench";
        let selected_tab = workbench_tab.unwrap_or_else(|| "general".into());

        let mut nav = v_flex()
            .gap_0p5()
            .child(settings_group_header("工作台", cx));
        nav = self.append_workbench_settings_group(nav, "工作台", on_workbench, &selected_tab, cx);
        nav = nav
            .child(settings_group_header("外观", cx))
            .child(self.workbench_settings_nav_row(
                "appearance",
                "外观",
                on_workbench && selected_tab == "appearance",
                cx,
            ))
            .child(self.hadron_settings_nav_row(
                "appearance",
                "会话外观",
                !on_workbench && target_key == "appearance",
                cx,
            ))
            .child(settings_group_header("模型座位", cx))
            .child(self.hadron_settings_nav_row(
                "providers",
                "座位",
                !on_workbench && target_key == "providers",
                cx,
            ))
            .child(self.hadron_settings_nav_row(
                "human",
                "用户",
                !on_workbench && target_key == "human",
                cx,
            ));

        let (active, catalogue) = roster;
        if !active.is_empty() {
            nav = nav.child(settings_roster_caption("启用", active.len(), true, cx));
            for (id, name) in active {
                let key = format!("quark:{id}");
                let selected = !on_workbench && target_key == key;
                nav = nav.child(self.hadron_settings_nav_row(&key, &name, selected, cx));
            }
        }
        if !catalogue.is_empty() {
            nav = nav.child(settings_roster_caption("目录", catalogue.len(), false, cx));
            for (id, name) in catalogue {
                let key = format!("quark:{id}");
                let selected = !on_workbench && target_key == key;
                nav = nav.child(self.hadron_settings_nav_row(&key, &name, selected, cx));
            }
        }
        nav = nav.child(self.add_seat_nav_row(cx));
        nav = nav
            .child(settings_group_header("会话扩展", cx))
            .child(self.hadron_settings_nav_row(
                "execution",
                "执行",
                !on_workbench && target_key == "execution",
                cx,
            ))
            .child(self.hadron_settings_nav_row(
                "environment",
                "环境",
                !on_workbench && target_key == "environment",
                cx,
            ))
            .child(self.hadron_settings_nav_row(
                "skills",
                "座位技能",
                !on_workbench && target_key == "skills",
                cx,
            ))
            .child(self.hadron_settings_nav_row(
                "schedules",
                "工作区定时",
                !on_workbench && target_key == "schedules",
                cx,
            ));
        nav =
            self.append_workbench_settings_group(nav, "会话扩展", on_workbench, &selected_tab, cx);
        nav = nav.child(settings_group_header("数据", cx));
        nav = self.append_workbench_settings_group(nav, "数据", on_workbench, &selected_tab, cx);

        let sidebar = v_flex()
            .flex_none()
            .w(px(220.))
            .h_full()
            .p_3()
            .gap_2()
            .bg(style::panel(cx))
            .border_r_1()
            .border_color(style::hairline(cx))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .pb_2()
                    .border_b_1()
                    .border_color(style::hairline(cx))
                    .child(
                        Icon::new(IconName::Settings)
                            .small()
                            .text_color(style::accent(cx)),
                    )
                    .child(div().text_sm().font_weight(FontWeight::BOLD).child("设置")),
            )
            .child(
                div()
                    .id("host-settings-nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(nav),
            );

        let body = if on_workbench {
            self.settings.clone().into_any_element()
        } else {
            chamber.update(cx, |chamber, cx| {
                chamber
                    .render_hadron_settings_panel(window, cx)
                    .into_any_element()
            })
        };

        h_flex()
            .size_full()
            .bg(style::panel(cx))
            .child(sidebar)
            .child(div().flex_1().min_w_0().h_full().child(body))
    }

    fn append_workbench_settings_group(
        &self,
        mut nav: gpui_kit::Div,
        group: &str,
        on_workbench: bool,
        selected_tab: &str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        for (id, label, tab_group) in WORKBENCH_SETTINGS_TABS {
            if *tab_group != group || *id == "model" || *id == "appearance" {
                continue;
            }
            nav = nav.child(self.workbench_settings_nav_row(
                id,
                label,
                on_workbench && selected_tab == *id,
                cx,
            ));
        }
        nav
    }

    fn workbench_settings_nav_row(
        &self,
        id: &str,
        label: &str,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab_id = id.to_string();
        settings_nav_row(format!("host-settings-wb-{id}"), label, selected, cx).on_click(
            cx.listener(move |this, _, window, cx| {
                this.session_chamber().update(cx, |chamber, cx| {
                    chamber.select_workbench_settings_tab(tab_id.clone(), window, cx);
                });
            }),
        )
    }

    fn hadron_settings_nav_row(
        &self,
        key: &str,
        label: &str,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = key.to_string();
        settings_nav_row(format!("host-settings-hd-{key}"), label, selected, cx).on_click(
            cx.listener(move |this, _, window, cx| {
                this.session_chamber().update(cx, |chamber, cx| {
                    chamber.select_hadron_settings_key(&key, window, cx);
                });
            }),
        )
    }

    fn add_seat_nav_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("host-settings-add-quark")
            .items_center()
            .gap_2()
            .w_full()
            .px_2()
            .py_1p5()
            .mt_2()
            .rounded_md()
            .border_1()
            .border_color(style::hairline(cx))
            .cursor_pointer()
            .hover(|s| s.bg(style::hover(cx)))
            .child(
                Icon::new(IconName::Plus)
                    .small()
                    .text_color(style::accent(cx)),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(style::accent(cx))
                    .child("添加座位"),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                this.session_chamber().update(cx, |chamber, cx| {
                    chamber.select_hadron_settings_key("providers", window, cx);
                });
            }))
    }
}

fn settings_group_header(title: &'static str, cx: &App) -> impl IntoElement {
    div()
        .px_1()
        .pt_3()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(title)
}

fn settings_roster_caption(
    title: &'static str,
    count: usize,
    accent: bool,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .px_1()
        .pt_2()
        .pb_0p5()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if accent {
                    style::accent(cx)
                } else {
                    cx.theme().muted_foreground
                })
                .child(title),
        )
        .child(
            div()
                .px_1p5()
                .rounded_full()
                .bg(style::raised(cx))
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format!("{count}")),
        )
}

fn settings_nav_row(
    id: String,
    label: &str,
    selected: bool,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    h_flex()
        .id(SharedString::from(id))
        .items_center()
        .w_full()
        .px_2()
        .py_1p5()
        .rounded_md()
        .border_1()
        .border_color(if selected {
            style::accent(cx)
        } else {
            gpui_kit::transparent_black()
        })
        .bg(if selected {
            style::raised(cx)
        } else {
            style::panel(cx)
        })
        .hover(|s| s.bg(style::hover(cx)))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .truncate()
                .text_color(if selected {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                })
                .child(label.to_string()),
        )
}
