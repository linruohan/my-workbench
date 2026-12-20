//! 标签列表。

use super::*;

impl TasksPane {
    pub(super) fn render_tag_list(
        &mut self,
        radius: Pixels,
        muted: Hsla,
        border: Hsla,
        accent: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rev = self.state.with(|s| s.repo.data_revision());
        let cache_stale = self
            .tag_count_cache
            .as_ref()
            .is_none_or(|(cache_rev, _)| *cache_rev != rev);
        if cache_stale {
            let cache = self.state.with(|s| {
                s.repo
                    .list_tags()
                    .into_iter()
                    .map(|tag| {
                        let count = s.repo.count_tasks_for_tag(&tag.id);
                        (tag, count)
                    })
                    .collect::<Vec<_>>()
            });
            self.tag_count_cache = Some((rev, cache));
        }
        let tags = self
            .tag_count_cache
            .as_ref()
            .map(|(_, rows)| rows.clone())
            .unwrap_or_default();
        if tags.is_empty() {
            return Empty::new()
                .header(
                    EmptyHeader::new()
                        .title(EmptyTitle::new().child("还没有标签"))
                        .description(
                            EmptyDescription::new().child("在任务详情里添加标签后，会出现在这里。"),
                        ),
                )
                .into_any_element();
        }
        let editing = self.editing_tag_id.clone();
        let pending = self.pending_delete_tag_id.clone();
        let rows = tags.into_iter().map(|(tag, count)| {
            let id = tag.id;
            let title = tag.title;
            let editing_this = editing.as_deref() == Some(id.as_str());
            let pending_delete = pending.as_deref() == Some(id.as_str());
            h_flex()
                .id(SharedString::from(format!("tag-row-{id}")))
                .w_full()
                .items_center()
                .gap_2()
                .px_2()
                .py_1p5()
                .rounded(radius)
                .border_1()
                .border_color(border)
                .hover(move |row| row.bg(accent.opacity(0.18)))
                .child(if editing_this {
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.tag_title).small())
                        .into_any_element()
                } else {
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().truncate().child(format!("#{title}")))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("{count} 个任务")),
                        )
                        .into_any_element()
                })
                .child(if editing_this {
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new(SharedString::from(format!("tag-save-{id}")))
                                .xsmall()
                                .primary()
                                .label("保存")
                                .on_click(cx.listener(|this, _, _, cx| this.commit_tag_edit(cx))),
                        )
                        .child(
                            Button::new(SharedString::from(format!("tag-cancel-{id}")))
                                .xsmall()
                                .ghost()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editing_tag_id = None;
                                    cx.notify();
                                })),
                        )
                        .into_any_element()
                } else {
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new(SharedString::from(format!("tag-edit-{id}")))
                                .xsmall()
                                .ghost()
                                .label("编辑")
                                .on_click({
                                    let id = id.clone();
                                    cx.listener(move |this, _, window, cx| {
                                        this.begin_tag_edit(&id, window, cx);
                                    })
                                }),
                        )
                        .child(
                            Button::new(SharedString::from(format!("tag-del-{id}")))
                                .xsmall()
                                .ghost()
                                .danger()
                                .label(if pending_delete {
                                    "确认删除"
                                } else {
                                    "删除"
                                })
                                .on_click({
                                    let id = id.clone();
                                    cx.listener(move |this, _, _, cx| this.delete_tag(&id, cx))
                                }),
                        )
                        .into_any_element()
                })
        });
        v_flex()
            .gap_1()
            .flex_1()
            .overflow_y_scrollbar()
            .children(rows)
            .into_any_element()
    }
}
