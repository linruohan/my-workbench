//! 通知浮层：筛选、稍后提醒与打开关联任务。

use super::*;

fn notification_kind_label(kind: wb_domain::NotificationKind) -> &'static str {
    use wb_domain::NotificationKind as K;
    match kind {
        K::TaskRemind => "任务提醒",
        K::DeadlineRemind => "截止提醒",
        K::EventRemind => "日程提醒",
        K::Agent => "会话",
        K::System => "系统",
    }
}

/// 通知面板筛选条上用的短标签（窄面板里放得下）。
fn notification_kind_short(kind: wb_domain::NotificationKind) -> &'static str {
    use wb_domain::NotificationKind as K;
    match kind {
        K::TaskRemind => "任务",
        K::DeadlineRemind => "截止",
        K::EventRemind => "日程",
        K::Agent => "会话",
        K::System => "系统",
    }
}

impl WorkbenchApp {
    /// 画出右上角通知面板。只在面板打开时调用。
    pub(super) fn render_notifications_panel(
        &mut self,
        entity: WeakEntity<Self>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rev = self.state.with(|s| s.repo.data_revision());
        if self.notification_rows_rev != rev {
            self.notification_rows = self.state.with(|s| s.repo.list_notifications());
            self.notification_rows_rev = rev;
        }
        let notes = self.notification_rows.clone();
        // 先按状态收一遍（只有未处理的算待办），再按类型筛。筛选条只列出
        // 当前真有通知的几种类型，窄面板里不会挤成两行。
        let open_notes: Vec<&wb_domain::AppNotification> = notes
            .iter()
            .filter(|n| {
                matches!(
                    n.status,
                    NotificationStatus::Pending | NotificationStatus::Delivered
                )
            })
            .collect();
        let filter = self.notification_filter;
        let visible: Vec<_> = open_notes
            .iter()
            .filter(|n| filter.is_none_or(|kind| n.kind == kind))
            .take(20)
            .map(|n| (*n).clone())
            .collect();
        let mut kinds_present: Vec<wb_domain::NotificationKind> = Vec::new();
        for note in &open_notes {
            if !kinds_present.contains(&note.kind) {
                kinds_present.push(note.kind);
            }
        }
        let filter_row = h_flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .mb_2()
            .when(!open_notes.is_empty(), |row| {
                let entity = entity.clone();
                row.child(
                    Button::new("notif-filter-all")
                        .xsmall()
                        .label("全部")
                        .selected(filter.is_none())
                        .on_click(move |_, _, app| {
                            if let Some(e) = entity.upgrade() {
                                e.update(app, |this, cx| {
                                    this.notification_filter = None;
                                    cx.notify();
                                });
                            }
                        }),
                )
            })
            .children(kinds_present.into_iter().map(|kind| {
                let entity = entity.clone();
                Button::new(SharedString::from(format!(
                    "notif-filter-{}",
                    notification_kind_short(kind)
                )))
                .xsmall()
                .label(notification_kind_short(kind))
                .selected(filter == Some(kind))
                .on_click(move |_, _, app| {
                    if let Some(e) = entity.upgrade() {
                        e.update(app, |this, cx| {
                            // 再点一下已选类型就取消筛选，回到全部。
                            this.notification_filter = if this.notification_filter == Some(kind) {
                                None
                            } else {
                                Some(kind)
                            };
                            cx.notify();
                        });
                    }
                })
            }));
        div()
            .absolute()
            .top(TITLE_BAR_HEIGHT)
            .right(px(12.))
            .w(px(320.))
            .max_h(px(420.))
            .rounded(style::panel_radius(cx))
            .border_1()
            .border_color(style::hairline(cx))
            .bg(style::card(cx))
            .text_color(cx.theme().popover_foreground)
            .p_3()
            .with_animation(
                "notifications-in",
                Animation::new(Duration::from_millis(160)),
                |panel, delta| panel.opacity(delta).mt(px(8.) * (1. - delta)),
            )
            .child(
                h_flex()
                    .items_center()
                    .mb_2()
                    .gap_2()
                    .child(div().font_bold().child("通知"))
                    .child(div().flex_1())
                    .when(!visible.is_empty(), |row| {
                        let entity = entity.clone();
                        row.child(
                            Button::new("dismiss-all")
                                .xsmall()
                                .ghost()
                                .label("全部关闭")
                                .on_click(move |_, _, app| {
                                    if let Some(e) = entity.upgrade() {
                                        e.update(app, |this, cx| {
                                            this.state.with_mut(|s| {
                                                s.repo.dismiss_all_notifications();
                                            });
                                            crate::state::persist_in_background(
                                                this.state.clone(),
                                                cx,
                                            );
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                    }),
            )
            .child(filter_row)
            .child(if visible.is_empty() {
                v_flex()
                    .items_center()
                    .gap_1()
                    .py_4()
                    .child(div().text_sm().child(if filter.is_some() {
                        "没有这一类通知"
                    } else {
                        "暂无通知"
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if filter.is_some() {
                                "换一个筛选，或关掉筛选看全部。"
                            } else {
                                "任务提醒和会话消息会出现在这里。"
                            }),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .gap_2()
                    .children(visible.into_iter().map(|n| {
                        let id = n.id.clone();
                        let ref_id = n.ref_id.clone();
                        let entity = entity.clone();
                        v_flex()
                            .gap_1()
                            .p_2()
                            .rounded(style::card_radius(cx))
                            .border_1()
                            .border_color(style::hairline(cx))
                            .bg(style::raised(cx))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().font_bold().child(n.title))
                                    .child(div().flex_1())
                                    .child(
                                        Tag::secondary()
                                            .xsmall()
                                            .child(notification_kind_label(n.kind)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(n.body),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .when(ref_id.is_some(), |row| {
                                        let entity = entity.clone();
                                        let task_id = ref_id.clone().unwrap();
                                        row.child(
                                            Button::new(SharedString::from(format!("open-{id}")))
                                                .xsmall()
                                                .ghost()
                                                .label("打开")
                                                .on_click(move |_, window, app| {
                                                    if let Some(e) = entity.upgrade() {
                                                        e.update(app, |this, cx| {
                                                            this.open_notification_task(
                                                                &task_id, window, cx,
                                                            );
                                                        });
                                                    }
                                                }),
                                        )
                                    })
                                    .child({
                                        let entity = entity.clone();
                                        let id = id.clone();
                                        Button::new(SharedString::from(format!("snooze-{id}")))
                                            .xsmall()
                                            .ghost()
                                            .label("稍后")
                                            .on_click(move |_, _, app| {
                                                if let Some(e) = entity.upgrade() {
                                                    e.update(app, |this, cx| {
                                                        let until = now_ms() + 15 * 60 * 1000;
                                                        this.state.with_mut(|s| {
                                                            s.repo.snooze_notification(&id, until);
                                                        });
                                                        crate::state::persist_in_background(
                                                            this.state.clone(),
                                                            cx,
                                                        );
                                                        cx.notify();
                                                    });
                                                }
                                            })
                                    })
                                    .child({
                                        let entity = entity.clone();
                                        Button::new(SharedString::from(format!("dismiss-{id}")))
                                            .xsmall()
                                            .ghost()
                                            .label("关闭")
                                            .on_click(move |_, _, app| {
                                                if let Some(e) = entity.upgrade() {
                                                    e.update(app, |this, cx| {
                                                        this.state.with_mut(|s| {
                                                            s.repo.dismiss_notification(&id);
                                                        });
                                                        crate::state::persist_in_background(
                                                            this.state.clone(),
                                                            cx,
                                                        );
                                                        cx.notify();
                                                    });
                                                }
                                            })
                                    }),
                            )
                    }))
                    .into_any_element()
            })
    }
}
