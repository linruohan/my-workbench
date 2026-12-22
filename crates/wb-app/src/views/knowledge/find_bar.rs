use super::*;

impl KnowledgePane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn find_replace_box(
        &self,
        cx: &mut Context<Self>,
        entity: WeakEntity<Self>,
        find_word: bool,
        find_case: bool,
        find_regex: bool,
        border: Hsla,
        popover: Hsla,
        popover_fg: Hsla,
        muted: Hsla,
        replace_status: String,
    ) -> impl IntoElement {
        v_flex()
            .absolute()
            .top_2()
            .right_2()
            .w(px(460.))
            .max_w_full()
            .p_2()
            .gap_1p5()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(border)
            .bg(popover)
            .text_color(popover_fg)
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .child(Input::new(&self.find).cleanable(true).flex_1())
                    .child({
                        let pane = entity.clone();
                        Toggle::new("kb-find-word")
                            .ghost()
                            .xsmall()
                            .label("W")
                            .tooltip("全词匹配")
                            .checked(find_word)
                            .on_click(move |checked, _, app| {
                                if let Some(view) = pane.upgrade() {
                                    view.update(app, |this, cx| {
                                        this.find_word = *checked;
                                        this.sync_editor_search(cx);
                                    });
                                }
                            })
                    })
                    .child({
                        let pane = entity.clone();
                        Toggle::new("kb-find-case")
                            .ghost()
                            .xsmall()
                            .label("Aa")
                            .tooltip("区分大小写")
                            .checked(find_case)
                            .on_click(move |checked, _, app| {
                                if let Some(view) = pane.upgrade() {
                                    view.update(app, |this, cx| {
                                        this.find_case = *checked;
                                        this.sync_editor_search(cx);
                                    });
                                }
                            })
                    })
                    .child({
                        let pane = entity.clone();
                        Toggle::new("kb-find-regex")
                            .ghost()
                            .xsmall()
                            .label("*")
                            .tooltip("正则表达式")
                            .checked(find_regex)
                            .on_click(move |checked, _, app| {
                                if let Some(view) = pane.upgrade() {
                                    view.update(app, |this, cx| {
                                        this.find_regex = *checked;
                                        this.sync_editor_search(cx);
                                    });
                                }
                            })
                    }),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .child(Input::new(&self.replace).cleanable(true).flex_1())
                    .child(
                        Button::new("kb-find-prev")
                            .xsmall()
                            .ghost()
                            .label("上一处")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.find_prev(window, cx);
                            })),
                    )
                    .child(
                        Button::new("kb-find-go")
                            .xsmall()
                            .ghost()
                            .label("下一处")
                            .tooltip("下一处；Enter 下一处，Shift+Enter 上一处")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.find_next(window, cx);
                            })),
                    )
                    .child(
                        Button::new("kb-repl")
                            .xsmall()
                            .ghost()
                            .label("替换")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.replace_once(window, cx);
                            })),
                    )
                    .child(
                        Button::new("kb-repl-all")
                            .xsmall()
                            .primary()
                            .label("全部替换")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.replace_all(window, cx);
                            })),
                    ),
            )
            .when(!replace_status.is_empty(), |box_| {
                box_.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(replace_status.clone()),
                )
            })
    }
}
