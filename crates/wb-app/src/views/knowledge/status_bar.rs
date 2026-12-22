use super::*;

impl KnowledgePane {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn note_status_bar(
        &mut self,
        cx: &mut Context<Self>,
        entity: WeakEntity<Self>,
        current: Option<String>,
        line_count: usize,
        char_count: usize,
        save_status: String,
        mode: KbMode,
        muted: Hsla,
        preview_zoom: f32,
        table_wrap: bool,
    ) -> impl IntoElement {
        let cur = current.clone().unwrap();
        self.ensure_backlinks(&cur, cx);
        let outgoing = self.outgoing_cache.clone();
        let backs = self.backlink_hits.clone();
        let out_n = outgoing.len();
        let back_n = backs.len();
        const LINK_CHIP_LIMIT: usize = 3;
        let extra_out = out_n.saturating_sub(LINK_CHIP_LIMIT);
        let extra_back = back_n.saturating_sub(LINK_CHIP_LIMIT);
        let outgoing: Vec<_> = outgoing.into_iter().take(LINK_CHIP_LIMIT).collect();
        let backs: Vec<_> = backs.into_iter().take(LINK_CHIP_LIMIT).collect();
        let entity = entity.clone();
        StatusBar::new()
            .left(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .min_w_0()
                    .child(div().text_xs().text_color(muted).child(format!(
                        "{line_count} 行 · {char_count} 字 · 出链 {out_n} · 反向 {back_n}"
                    )))
                    .when(!save_status.is_empty(), |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(if save_status.starts_with("已保存") {
                                    muted
                                } else {
                                    cx.theme().warning
                                })
                                .child(save_status.clone()),
                        )
                    })
                    .children(outgoing.into_iter().enumerate().map(|(i, (label, path))| {
                        let entity = entity.clone();
                        let resolved = path.clone();
                        Button::new(SharedString::from(format!("wiki-out-{i}")))
                            .xsmall()
                            .ghost()
                            .label(if path.is_some() {
                                format!("→ [[{label}]]")
                            } else {
                                format!("→ [[{label}]] ?")
                            })
                            .disabled(path.is_none())
                            .on_click(move |_, window, app| {
                                if let (Some(p), Some(e)) = (resolved.as_ref(), entity.upgrade()) {
                                    let p = p.clone();
                                    e.update(app, |this, cx| this.open_file(&p, window, cx));
                                }
                            })
                    }))
                    .children(backs.into_iter().enumerate().map(|(i, (path, rel))| {
                        let entity = entity.clone();
                        Button::new(SharedString::from(format!("wiki-back-{i}")))
                            .xsmall()
                            .ghost()
                            .label(format!("← {rel}"))
                            .on_click(move |_, window, app| {
                                if let Some(e) = entity.upgrade() {
                                    let p = path.clone();
                                    e.update(app, |this, cx| this.open_file(&p, window, cx));
                                }
                            })
                    }))
                    .when(extra_out > 0, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("出链 +{extra_out}")),
                        )
                    })
                    .when(extra_back > 0, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("反向 +{extra_back}")),
                        )
                    }),
            )
            .when(matches!(mode, KbMode::Live | KbMode::Preview), |bar| {
                bar.right(
                    Button::new("kb-zoom")
                        .ghost()
                        .xsmall()
                        .label(format!("预览 {:.0}%", preview_zoom * 100.))
                        .on_click(cx.listener(|this, _, _, cx| this.cycle_preview_zoom(cx))),
                )
                .right(
                    Button::new("kb-locate")
                        .ghost()
                        .xsmall()
                        .label("定位")
                        .tooltip("把预览里选中的位置对应到源码 (Ctrl+Shift+E)")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.locate_source_from_preview(cx)),
                        ),
                )
                .right(
                    Button::new("kb-table")
                        .ghost()
                        .xsmall()
                        .label(if table_wrap { "换行" } else { "横滚" })
                        .tooltip(if table_wrap {
                            "表格按宽度换行"
                        } else {
                            "表格横向滚动"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.table_wrap = !this.table_wrap;
                            cx.notify();
                        })),
                )
            })
    }
}
