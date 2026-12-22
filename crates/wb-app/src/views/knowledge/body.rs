//! 知识库右侧工具条、编辑区与状态栏。

use super::*;

impl KnowledgePane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_body(
        &mut self,
        cx: &mut Context<Self>,
        entity: WeakEntity<Self>,
        current: Option<String>,
        line_count: usize,
        char_count: usize,
        save_status: String,
        mode: KbMode,
        replace_status: String,
        current_root: Option<String>,
        preview_zoom: f32,
        table_wrap: bool,
        find_open: bool,
        find_word: bool,
        find_case: bool,
        find_regex: bool,
        muted: Hsla,
        border: Hsla,
        popover: Hsla,
        popover_fg: Hsla,
    ) -> impl IntoElement {
        let file_label = current
            .as_deref()
            .and_then(|path| Path::new(path).file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未打开笔记".to_string());
        v_flex()
                    .flex_1()
                    .h_full()
                    .p_3()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_sm()
                                    .text_color(muted)
                                    .child(file_label),
                            )
                            .child(
                                // 三段切换，对应 winc 标签栏右端的 Source / Split / Preview。
                                TabBar::new("kb-mode-switch")
                                    .segmented()
                                    .selected_index(match mode {
                                        KbMode::Live => 0,
                                        KbMode::Source => 1,
                                        KbMode::Preview => 2,
                                    })
                                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                        let mode = match *ix {
                                            0 => KbMode::Live,
                                            1 => KbMode::Source,
                                            _ => KbMode::Preview,
                                        };
                                        this.set_mode(mode, cx);
                                    }))
                                    .child(Tab::new().label("分栏"))
                                    .child(Tab::new().label("源码"))
                                    .child(Tab::new().label("预览")),
                            )
                            .child(
                                Button::new("kb-find-toggle")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Search)
                                    .tooltip("查找 (Ctrl+F)")
                                    .selected(find_open)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.find_open {
                                            this.close_find(cx);
                                        } else {
                                            this.open_find(window, cx);
                                        }
                                    })),
                            )
                            .child({
                                let pane = entity.clone();
                                let path = current.clone();
                                Button::new("kb-more")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Ellipsis)
                                    .tooltip("更多")
                                    .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                                        let pane_live = pane.clone();
                                        let pane_source = pane.clone();
                                        let pane_preview = pane.clone();
                                        let pane_new = pane.clone();
                                        let reveal_path = path.clone();
                                        let can_create = current_root.is_some();
                                        menu.item(
                                            PopupMenuItem::new("分栏预览 (Ctrl+1)")
                                                .checked(mode == KbMode::Live)
                                                .on_click(move |_, _window, app| {
                                                    if let Some(view) = pane_live.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.set_mode(KbMode::Live, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("仅源码 (Ctrl+2)")
                                                .checked(mode == KbMode::Source)
                                                .on_click(move |_, _window, app| {
                                                    if let Some(view) = pane_source.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.set_mode(KbMode::Source, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("仅预览 (Ctrl+3)")
                                                .checked(mode == KbMode::Preview)
                                                .on_click(move |_, _window, app| {
                                                    if let Some(view) = pane_preview.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.set_mode(KbMode::Preview, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .separator()
                                        .item(
                                            PopupMenuItem::new("新建笔记")
                                                .disabled(!can_create)
                                                .on_click(move |_, window, app| {
                                                    if let Some(view) = pane_new.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.new_md(window, cx)
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("在资源管理器中显示")
                                                .disabled(reveal_path.is_none())
                                                .on_click(move |_, _, cx| {
                                                    if let Some(path) = reveal_path.as_ref() {
                                                        cx.reveal_path(Path::new(path));
                                                    }
                                                }),
                                        )
                                    })
                            }),
                    )
                    .when(current.is_none(), |col| {
                        col.child(
                            div()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .child(
                                    v_flex()
                                        .gap_3()
                                        .items_center()
                                        .max_w(px(320.))
                                        .child(
                                            Icon::new(IconName::BookOpen)
                                                .size(px(40.))
                                                .text_color(muted),
                                        )
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .child("选择或新建一篇笔记"),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(muted)
                                                .text_center()
                                                .child(
                                                    "左侧可折叠目录并检索正文；Ctrl+F 查找替换；[[笔记名]] 会出现在底栏。",
                                                ),
                                        )
                                        .child(
                                            Button::new("kb-empty-new")
                                                .primary()
                                                .icon(IconName::Plus)
                                                .label("新建 Markdown")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.new_md(window, cx);
                                                })),
                                        ),
                                ),
                        )
                    })
                    .when(current.is_some(), |col| {
                        col.child({
                            let entity = entity.clone();
                            let editor = match mode {
                                KbMode::Live => {
                                    h_resizable("kb-live")
                                        .child(resizable_panel().child(kb_surface(
                                            cx,
                                            "Markdown 源码",
                                            self.kb_source_editor(cx),
                                        )))
                                        .child(resizable_panel().child(kb_surface(
                                            cx,
                                            "渲染预览",
                                            self.kb_preview(&entity, cx),
                                        )))
                                        .into_any_element()
                                }
                                KbMode::Source => div()
                                    .size_full()
                                    .child(kb_surface(
                                        cx,
                                        "Markdown 源码",
                                        self.kb_source_editor(cx),
                                    ))
                                    .into_any_element(),
                                KbMode::Preview => div()
                                    .size_full()
                                    .child(kb_surface(
                                        cx,
                                        "渲染预览",
                                        self.kb_preview(&entity, cx),
                                    ))
                                    .into_any_element()
                            };
                            div()
                                .flex_1()
                                .relative()
                                .overflow_hidden()
                                .child(editor)
                                .when(find_open, |wrap| {
                                    wrap.child(self.find_replace_box(
                                        cx,
                                        entity.clone(),
                                        find_word,
                                        find_case,
                                        find_regex,
                                        border,
                                        popover,
                                        popover_fg,
                                        muted,
                                        replace_status.clone(),
                                    ))
                                })
                                .into_any_element()
                        })
                        .child(self.note_status_bar(
                            cx,
                            entity.clone(),
                            current.clone(),
                            line_count,
                            char_count,
                            save_status.clone(),
                            mode,
                            muted,
                            preview_zoom,
                            table_wrap,
                        ))
                    })
    }
}
