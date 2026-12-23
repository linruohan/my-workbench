//! 工作台左侧导航。
//!
//! 宿主（wb-app）只注入「分组 + 条目 + 点击回调」，具体的视觉由 chamber
//! 用 hadron 的深色玻璃风格绘制。这样左中右三栏共享同一套皮肤，宿主不必
//! 再维护一份 gpui-kit 浅色侧边栏，也避免两边样式长期漂移。

use super::*;

/// 导航条目的语义图标。宿主只描述「这是什么」，映射到什么图标由 chamber 决定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkbenchNavIcon {
    Today,
    Inbox,
    Done,
    Planner,
    Timed,
    Tags,
    Project,
    Knowledge,
    Agent,
    Session,
    Settings,
    NewProject,
    /// 归档 / 显示归档会话。
    Archive,
    /// 行尾「更多」按钮（会话菜单）。
    More,
    /// 折叠/展开箭头。
    ChevronRight,
    ChevronDown,
}

impl WorkbenchNavIcon {
    /// 把语义图标映射成 gpui-kit 完整 Lucide 目录里的图标。
    ///
    /// 用完整目录（`gpui_kit::assets::IconName`）而不是组件的默认子集：
    /// Archive / Trash 这类图标不在默认集里，左栏归档与会话菜单要用。
    fn icon_name(self) -> gpui_kit::assets::IconName {
        use gpui_kit::assets::IconName as Full;
        match self {
            Self::Today | Self::Planner => Full::Calendar,
            Self::Inbox => Full::Inbox,
            Self::Done => Full::Check,
            Self::Timed => Full::SquareTerminal,
            Self::Tags => Full::Star,
            Self::Project => Full::Folder,
            Self::Knowledge => Full::BookOpen,
            Self::Agent => Full::Bot,
            Self::Session => Full::FileText,
            Self::Settings => Full::Settings,
            Self::NewProject => Full::Plus,
            Self::Archive => Full::Archive,
            Self::More => Full::Ellipsis,
            Self::ChevronRight => Full::ChevronRight,
            Self::ChevronDown => Full::ChevronDown,
        }
    }
}

/// 左栏的一行导航。
#[derive(Clone, Debug)]
pub struct WorkbenchNavItem {
    /// 宿主的页面标识，点击时原样回传。
    pub id: String,
    pub label: String,
    pub icon: WorkbenchNavIcon,
    /// 行尾的数字徽标（为 0 或 None 时不画）。
    pub badge: Option<usize>,
    pub active: bool,
    /// 是否作为子项缩进显示（例如工作区下面的会话行）。
    pub indent: bool,
    /// 行尾动作按钮：(回传给宿主的 id, 图标)。点击时不会触发整行点击。
    pub action: Option<(String, WorkbenchNavIcon)>,
    /// 行尾「更多」按钮的下拉菜单：(回传给宿主的 id, 菜单文案)。
    /// 有值时行尾按钮变成一个 ⋯ 菜单，点开后才把某一项的 id 回传宿主。
    pub menu: Option<Vec<(String, String)>>,
    /// 悬停该行时才出现行尾的动作按钮（例如工作区行的「+」新建会话）。
    pub hover_action: Option<(String, WorkbenchNavIcon)>,
    /// 不可用行的灰显标记（例如路径当前不可达的工作区）：图标与文字都降一级，
    /// 点击仍会回传宿主，由宿主决定怎么提示。
    pub muted: bool,
}

impl WorkbenchNavItem {
    /// 新建一行导航；默认未选中、无徽标、不缩进、无行尾动作。
    pub fn new(id: impl Into<String>, label: impl Into<String>, icon: WorkbenchNavIcon) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon,
            badge: None,
            active: false,
            indent: false,
            action: None,
            menu: None,
            hover_action: None,
            muted: false,
        }
    }

    /// 设置行尾计数徽标（0 会被忽略）。
    pub fn badge(mut self, count: usize) -> Self {
        self.badge = Some(count);
        self
    }

    /// 设置当前是否选中（决定高亮底色与图标强调色）。
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// 标记为子项：渲染时整体左缩进，用来表达「会话挂在某个工作区下」。
    pub fn indent(mut self, indent: bool) -> Self {
        self.indent = indent;
        self
    }

    /// 在行尾挂一个动作按钮（例如会话行的「更多」→ 重命名）。
    pub fn action(mut self, id: impl Into<String>, icon: WorkbenchNavIcon) -> Self {
        self.action = Some((id.into(), icon));
        self
    }

    /// 把行尾按钮换成下拉菜单：每项点击时把对应 id 回传给宿主。
    pub fn menu(mut self, entries: Vec<(String, String)>) -> Self {
        self.menu = Some(entries);
        self
    }

    /// 悬停整行时才显示的行尾动作按钮。
    pub fn hover_action(mut self, id: impl Into<String>, icon: WorkbenchNavIcon) -> Self {
        self.hover_action = Some((id.into(), icon));
        self
    }

    /// 标记为灰显（不可用）：文字与图标都用 muted 色。
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }
}

/// 带标题的一组导航条目，标题右侧可挂若干动作按钮（从左到右渲染）。
#[derive(Clone, Debug)]
pub struct WorkbenchNavGroup {
    pub title: String,
    pub items: Vec<WorkbenchNavItem>,
    /// 组标题右侧的动作按钮：(回传给宿主的 id, 图标)。
    pub actions: Vec<(String, WorkbenchNavIcon)>,
}

impl WorkbenchNavGroup {
    /// 新建一个空分组。
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            items: Vec::new(),
            actions: Vec::new(),
        }
    }

    /// 一次性填入分组内的条目。
    pub fn items(mut self, items: Vec<WorkbenchNavItem>) -> Self {
        self.items = items;
        self
    }

    /// 在组标题右侧追加一个动作按钮（例如「新建项目」）。
    pub fn action(mut self, id: impl Into<String>, icon: WorkbenchNavIcon) -> Self {
        self.actions.push((id.into(), icon));
        self
    }

    /// 一次性设置组标题右侧的动作按钮，按顺序从左到右渲染。
    pub fn actions(mut self, actions: Vec<(String, WorkbenchNavIcon)>) -> Self {
        self.actions = actions;
        self
    }
}

impl Chamber {
    /// 注入左侧导航内容：分组列表 + 底部固定项（账户/设置）。
    ///
    /// 宿主每次渲染前调用即可；这里只保存快照，不触发额外重绘。
    pub fn set_workbench_nav(
        &mut self,
        groups: Vec<WorkbenchNavGroup>,
        footer: Option<WorkbenchNavItem>,
    ) {
        self.workbench_nav_groups = groups;
        self.workbench_nav_footer = footer;
    }

    /// 注入导航点击回调；chamber 不感知宿主有什么页面。
    pub fn set_workbench_nav_handler<F>(&mut self, handler: F)
    where
        F: Fn(&str, &mut Window, &mut App) + 'static,
    {
        self.workbench_nav_select = Some(Box::new(handler));
    }

    /// 把一次导航点击转交给宿主，并重绘选中态。
    ///
    /// 会话/工作区动作一律交给宿主处理：宿主会用 `cx.defer_in` 延后一帧再操作
    /// chamber，避免在 chamber 自己的点击回调里对同一个 Entity 重入借用。
    fn select_workbench_nav(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.workbench_nav_select.as_ref() {
            handler(id, window, cx);
        }
        cx.notify();
    }

    /// 嵌入模式的左侧栏：分组导航 + 底部账户/设置。
    ///
    /// `collapsed` 为真时只留图标列，与宿主的分栏宽度（48px）配合使用。
    /// 宽度与拖拽由宿主的 `resizable_panel` 控制，这里只负责内容本身。
    pub fn render_sidebar_surface(
        &mut self,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let groups = self.workbench_nav_groups.clone();
        let footer = self.workbench_nav_footer.clone();

        let mut column = v_flex()
            .size_full()
            .min_h_0()
            .gap_1()
            .p_2()
            .overflow_hidden()
            // 与聊天区/右栏同一块深色底，保证三栏是一套皮肤。
            .bg(theme::bg_base())
            .text_color(theme::text());

        if !collapsed {
            column = column.child(
                h_flex()
                    .flex_none()
                    .h_7()
                    .px_1()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .text_color(theme::text_muted())
                    .child(Icon::new(IconName::LayoutDashboard).small())
                    .child("工作台"),
            );
        }

        let mut body = v_flex()
            .id("wb-nav-scroll")
            .flex_1()
            .min_h_0()
            .gap_3()
            .overflow_y_scroll();
        for group in &groups {
            body = body.child(self.render_nav_group(group, collapsed, cx));
        }
        column = column.child(body);

        if let Some(item) = footer.as_ref() {
            column = column.child(self.render_nav_row(item, collapsed, cx));
        }
        column
    }

    /// 画一个导航分组：标题（含可选动作按钮）+ 若干行。
    fn render_nav_group(
        &self,
        group: &WorkbenchNavGroup,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut column = v_flex().w_full().gap_0p5();

        // 空标题表示「无分组」的平级条目（知识库 / 定时任务 / Agent）。
        if !collapsed && !group.title.is_empty() {
            let mut header = h_flex()
                .flex_none()
                .px_2()
                .pt_1()
                .pb_1()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(theme::text_muted())
                        .child(group.title.clone()),
                );
            if !group.actions.is_empty() {
                let mut actions = h_flex().flex_none().gap_1().items_center();
                for (action_id, icon) in &group.actions {
                    let action_id = action_id.clone();
                    actions = actions.child(
                        div()
                            .id(SharedString::from(format!("wb-nav-action-{action_id}")))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::bg_surface_raised()))
                            .child(Icon::new(icon.icon_name()).xsmall())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_workbench_nav(&action_id, window, cx);
                            })),
                    );
                }
                header = header.child(actions);
            }
            column = column.child(header);
        }

        for item in &group.items {
            column = column.child(self.render_nav_row(item, collapsed, cx));
        }
        column
    }

    /// 画一行导航：图标 + 标签 + 可选徽标；选中态用抬升底色 + 细高光边。
    fn render_nav_row(
        &self,
        item: &WorkbenchNavItem,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav_id = item.id.clone();
        let tip = item.label.clone();
        let active = item.active;
        let muted = item.muted;
        let badge = item.badge.filter(|count| *count > 0);
        // 悬停组名按行唯一：行尾「+」只在鼠标划过这一行时出现。
        let hover_group = SharedString::from(format!("wb-nav-hover-{}", item.id));

        let mut row = h_flex()
            .id(SharedString::from(format!("wb-nav-{}", item.id)))
            .flex_none()
            .h_8()
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(if active {
                theme::glass_highlight()
            } else {
                gpui_kit::Hsla::transparent_black()
            })
            .bg(if active {
                theme::bg_surface_raised()
            } else {
                rgba(0x00000000)
            })
            .cursor_pointer()
            .hover(|s| s.bg(theme::bg_surface()))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .group(hover_group.clone())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .text_color(if muted {
                        theme::text_muted()
                    } else if active {
                        theme::accent()
                    } else {
                        theme::text_muted()
                    })
                    .child(Icon::new(item.icon.icon_name()).small()),
            );

        if !collapsed {
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(if muted {
                        theme::text_muted()
                    } else if active {
                        theme::text()
                    } else {
                        theme::text_secondary()
                    })
                    .child(item.label.clone()),
            );
            if let Some(count) = badge {
                row = row.child(
                    div()
                        .flex_none()
                        .px_1p5()
                        .rounded_full()
                        .bg(theme::bg_surface_raised())
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(count.to_string()),
                );
            }
            // 行尾「更多」：下拉菜单（重命名 / 归档 / 删除），点某一项才回传宿主。
            if let Some(entries) = item.menu.clone() {
                let weak = cx.entity().downgrade();
                row = row.child(
                    Button::new(SharedString::from(format!("wb-nav-menu-{}", item.id)))
                        .ghost()
                        .xsmall()
                        .icon(Icon::new(WorkbenchNavIcon::More.icon_name()).xsmall())
                        .dropdown_menu(move |menu, _window, _cx| {
                            entries.iter().fold(menu, |menu, (action_id, label)| {
                                let action_id = action_id.clone();
                                let weak = weak.clone();
                                menu.item(PopupMenuItem::new(label.clone()).on_click(
                                    move |_, window, cx| {
                                        if let Some(chamber) = weak.upgrade() {
                                            chamber.update(cx, |this, cx| {
                                                this.select_workbench_nav(&action_id, window, cx)
                                            });
                                        }
                                    },
                                ))
                            })
                        }),
                );
            }
            // 悬停才出现的行尾按钮（工作区行的「+」新建会话）。
            if let Some((action_id, icon)) = item.hover_action.clone() {
                row = row.child(
                    div()
                        .id(SharedString::from(format!(
                            "wb-nav-hover-action-{action_id}"
                        )))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .rounded_sm()
                        .cursor_pointer()
                        .invisible()
                        .group_hover(hover_group.clone(), |this| this.visible())
                        .hover(|s| s.bg(theme::bg_surface_raised()))
                        .child(
                            Icon::new(icon.icon_name())
                                .xsmall()
                                .text_color(theme::text_muted()),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.select_workbench_nav(&action_id, window, cx);
                        })),
                );
            }
            // 行尾「更多」：只在展开态显示，点击时吞掉事件，避免顺带切换会话。
            if let Some((action_id, icon)) = item.action.clone() {
                let action_id = action_id.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(format!("wb-nav-row-action-{action_id}")))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::bg_surface_raised()))
                        .child(
                            Icon::new(icon.icon_name())
                                .xsmall()
                                .text_color(theme::text_muted()),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            // 动作按钮与整行点击互斥：先阻止冒泡再转交宿主。
                            cx.stop_propagation();
                            this.select_workbench_nav(&action_id, window, cx);
                        })),
                );
            }
        }

        row.when(item.indent && !collapsed, |this| this.pl_5())
            .when(collapsed, |this| this.justify_center().px_0())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_workbench_nav(&nav_id, window, cx);
            }))
    }
}
