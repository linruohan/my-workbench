//! 设置、命令面板、重命名与通知浮层。

use super::*;

impl WorkbenchApp {
    pub(super) fn render_host_overlays(
        &mut self,
        window: &mut Window,
        nav: AppNav,
        palette_open: bool,
        notifications_open: bool,
        entity: WeakEntity<Self>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .absolute()
            .inset_0()
            // Hadron 的悬浮层（应用菜单/关于/更新日志/进程管理/REPL/项目切换/toast）
            // 必须由「当前前台会话」的 chamber 渲染：这些浮层的开关状态（设置向导、
            // toast、应用菜单等）都存在会话 chamber 里，用壳 chamber 渲染会出现
            // "点击后状态变了但浮层不出现"——表现为按钮点了没反应。
            .child({
                let overlay_chamber = self
                    .active_session_chamber()
                    .unwrap_or_else(|| self.chamber.clone());
                overlay_chamber.update(cx, |chamber, cx| {
                    chamber.render_overlays(window, cx).into_any_element()
                })
            })
            // 设置浮层：参考 hadron，居中卡片 + 遮罩 + 右上角关闭按钮，不占满主区。
            .when(nav == AppNav::Settings, |root| {
                // 当前工作台页仍由完整设置面板渲染；外观/技能则合并进 hadron 内置页。
                let page = self.settings.clone().into_any_element();
                let injected = self.settings.update(cx, |pane, cx| {
                    let mut injected = pane.merged_injected_settings(cx);
                    injected.page = Some(page);
                    injected
                });
                let settings_card = self.chamber.update(cx, |chamber, cx| {
                    chamber
                        .render_settings_surface(window, cx, injected)
                        .into_any_element()
                });
                root.child(
                    div()
                        .id("settings-modal-backdrop")
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(cx.theme().overlay)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                let back = this.state.with(|s| s.nav_before_settings);
                                this.set_nav(back, cx);
                            }),
                        )
                        .child(
                            div()
                                .relative()
                                .occlude()
                                .w(relative(0.92))
                                .h(relative(0.9))
                                .max_w(px(1120.))
                                .max_h(px(760.))
                                .rounded(style::panel_radius(cx))
                                .overflow_hidden()
                                .child(settings_card)
                                .child(
                                    div().absolute().top(px(8.)).right(px(8.)).child(
                                        Button::new("settings-modal-close")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::WindowClose)
                                            .tooltip("关闭设置")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let back =
                                                    this.state.with(|s| s.nav_before_settings);
                                                this.set_nav(back, cx);
                                            })),
                                    ),
                                ),
                        ),
                )
            })
            .when(palette_open, |root| {
                root.child(self.palette.clone().into_any_element())
            })
            // 会话重命名弹窗：盖在所有浮层之上，保存/取消都回传宿主。
            .when_some(self.rename.clone(), |root, dialog| {
                root.child(dialog.into_any_element())
            })
            .when(notifications_open, |root| {
                root.child(self.render_notifications_panel(entity.clone(), cx))
            })
    }
}
