//! 命令面板结果列表渲染。

use super::*;

impl Render for CommandPalette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.filtered(cx);
        let entity = cx.weak_entity();
        // 结果被上限截断时在底部说明，而不是静默「搜不到 / 看不到」。
        let mut hints: Vec<String> = Vec::new();
        if self.body_truncated
            && self
                .body_for
                .eq_ignore_ascii_case(self.query.read(cx).value().trim())
        {
            hints.push(format!(
                "正文匹配只显示前 {BODY_HIT_LIMIT} 条，加长关键词可缩小范围"
            ));
        }
        if self.kb_index.as_ref().is_some_and(|idx| idx.truncated) {
            hints.push(format!("知识库文件只索引了前 {KB_INDEX_LIMIT} 篇"));
        }

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt_20()
            .bg(style::scrim(cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.state.with_mut(|s| s.palette_open = false);
                    cx.notify();
                }),
            )
            .child(
                v_flex()
                    .w(px(560.))
                    .max_h(px(420.))
                    .rounded(style::panel_radius(cx))
                    .bg(style::card(cx))
                    .text_color(cx.theme().popover_foreground)
                    .border_1()
                    .border_color(style::hairline(cx))
                    .p_3()
                    .gap_2()
                    .on_mouse_down(MouseButton::Left, |_, _, _| {})
                    .with_animation(
                        "palette-in",
                        Animation::new(Duration::from_millis(140)),
                        |panel, delta| panel.opacity(delta).mt(px(10.) * (1. - delta)),
                    )
                    .child(Input::new(&self.query))
                    .when(items.is_empty(), |panel| {
                        panel.child(
                            v_flex()
                                .px_2()
                                .py_3()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("没有匹配项"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("换个关键词，或输入任务、知识库、页面名。"),
                                ),
                        )
                    })
                    .child(v_flex().gap_1().overflow_y_scrollbar().children(
                        items.into_iter().enumerate().map(|(index, item)| {
                            let entity = entity.clone();
                            let label = item.label.clone();
                            let kind = item.kind;
                            let accent = cx.theme().primary;
                            div()
                                .id(SharedString::from(item.id.clone()))
                                .p_2()
                                .rounded(cx.theme().radius)
                                .when(index == 0, |row| {
                                    row.bg(cx.theme().accent).border_l_2().border_color(accent)
                                })
                                .hover(|d| d.bg(cx.theme().accent))
                                .cursor_pointer()
                                .child(
                                    h_flex().justify_between().child(label).child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(kind),
                                    ),
                                )
                                .on_mouse_down(MouseButton::Left, move |_, window, app| {
                                    if let Some(e) = entity.upgrade() {
                                        e.update(app, |this, cx| {
                                            this.activate(item.clone(), window, cx);
                                        });
                                    }
                                })
                        }),
                    ))
                    .when(!hints.is_empty(), |panel| {
                        panel.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(hints.join(" · ")),
                        )
                    }),
            )
    }
}
