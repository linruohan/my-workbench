//! 知识库左侧库切换、过滤与文件树。

use super::*;

impl KnowledgePane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        border: Hsla,
        library_label: String,
        library_roots: Vec<String>,
        current_root: Option<String>,
        entity: WeakEntity<Self>,
        files_truncated: bool,
        tree_rows: Rc<Vec<KbTreeRow>>,
        filtering: bool,
        reveal_current: bool,
        current: Option<String>,
        find_query: Option<String>,
        muted: Hsla,
    ) -> impl IntoElement {
        v_flex()
                    .w(px(280.))
                    .h_full()
                    .border_r_1()
                    .border_color(border)
                    .bg(style::panel(cx))
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("知识库笔记 · 本机目录"),
                    )
                    .child({
                        let lib = Button::new("kb-lib")
                            .small()
                            .outline()
                            .w_full()
                            .icon(IconName::Folder)
                            .label(library_label);
                        if library_roots.is_empty() {
                            lib.on_click(cx.listener(|this, _, _, cx| this.add_root(cx)))
                                .into_any_element()
                        } else {
                            let pane = entity.clone();
                            let roots = library_roots.clone();
                            let active = current_root.clone();
                            lib.dropdown_menu(move |menu, _, _| {
                                let mut menu = menu;
                                for root in roots.iter() {
                                    let pane = pane.clone();
                                    let path = root.clone();
                                    let name = Path::new(root)
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .filter(|n| !n.is_empty())
                                        .unwrap_or_else(|| root.clone());
                                    menu = menu.item(
                                        PopupMenuItem::new(name)
                                            .checked(active.as_deref() == Some(path.as_str()))
                                            .on_click(move |_, _window, app| {
                                                if let Some(view) = pane.upgrade() {
                                                    let path = path.clone();
                                                    view.update(app, |this, cx| {
                                                        this.switch_root(path, cx);
                                                    });
                                                }
                                            }),
                                    );
                                }
                                let pane_add = pane.clone();
                                menu.separator().item(
                                    PopupMenuItem::new("添加库…").on_click(move |_, _window, app| {
                                        if let Some(view) = pane_add.upgrade() {
                                            view.update(app, |this, cx| this.add_root(cx));
                                        }
                                    }),
                                )
                            })
                            .into_any_element()
                        }
                    })
                    .child(Input::new(&self.filter).cleanable(true))
                    .when(files_truncated, |col| {
                        col.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!(
                                    "库里文件超过 {KB_FILE_LIMIT} 篇，只列出前 {KB_FILE_LIMIT} 篇；链接解析与搜索也只覆盖这部分"
                                )),
                        )
                    })
                    .child(if tree_rows.is_empty() {
                        Empty::new()
                            .header(
                                EmptyHeader::new()
                                    .title(EmptyTitle::new().child(if filtering {
                                        "没有匹配的文件"
                                    } else {
                                        "还没有笔记"
                                    }))
                                    .description(EmptyDescription::new().child(if filtering {
                                        "换个关键词，或清空过滤看全部。"
                                    } else {
                                        "这个知识库里没有可打开的笔记。"
                                    })),
                            )
                            .into_any_element()
                    } else {
                        // 文件树走虚拟列表：库上千篇时只构造视口内的行。
                        self.sync_tree_list_len(tree_rows.len());
                        if reveal_current
                            && let Some(ix) = tree_rows.iter().position(|row| {
                                row.file_path.as_deref() == current.as_deref()
                            })
                        {
                            self.tree_list.scroll_to_reveal_item(ix);
                            // 目标行可能还没测量过，第二帧按真实行高再对一次。
                            cx.defer_in(window, move |this, _, _| {
                                this.tree_list.scroll_to_reveal_item(ix);
                            });
                        }
                        let row_entity = entity.clone();
                        let row_current = current.clone();
                        let row_find = find_query.clone();
                        let accent = cx.theme().accent;
                        let radius = cx.theme().radius;
                        let rows = tree_rows.clone();
                        gpui_kit::list(self.tree_list.clone(), move |ix, _window, _cx| {
                            match rows.get(ix) {
                                Some(row) => kb_tree_row_element(
                                    row,
                                    row_current.as_deref(),
                                    row_find.as_deref(),
                                    accent,
                                    muted,
                                    radius,
                                    &row_entity,
                                ),
                                None => div().into_any_element(),
                            }
                        })
                        .flex_1()
                        .min_h_0()
                        .into_any_element()
                    })
    }
}
