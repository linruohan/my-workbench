//! 知识库面板：三态编辑、侧栏与预览布局。

use super::*;

impl Render for KnowledgePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::frame_trace::frame_tick("knowledge");
        self.apply_pending_open(window, cx);
        let pending = self.state.with(|s| s.kb_current_file.clone());
        if let Some(path) = pending {
            if self.current.as_deref() != Some(path.as_str())
                && self.opening_path.as_deref() != Some(path.as_str())
            {
                self.open_file(&path, window, cx);
            }
        }
        let pending_query = self.state.with_mut(|s| s.kb_pending_query.take());
        if let Some(query) = pending_query {
            self.find.update(cx, |input, cx| {
                input.set_value(query, window, cx);
            });
            self.find_next(window, cx);
        }
        let filter_raw = self.filter.read(cx).value().to_string();
        let filter = filter_raw.trim().to_lowercase();
        let filtering = !filter.is_empty();
        ensure_file_tree(self, &filter_raw, &filter, filtering, cx);
        let entity = cx.weak_entity();
        let current = self.current.clone();
        let find_query = filtering
            .then_some(filter_raw.trim())
            .filter(|q| !q.is_empty())
            .map(str::to_string);
        let reveal_current = self.reveal_current_file();
        self.ensure_tree_rows(filtering);
        let tree_rows = self.tree_rows.clone();
        let library_label = self.library_label();
        let library_roots = self.library_roots();
        let current_root = self.root().map(|p| p.to_string_lossy().into_owned());
        if self.outgoing_dirty {
            let text = self.editor.read(cx).value().to_string();
            self.refresh_doc_cache(&text);
        }
        let line_count = self.doc_lines;
        let char_count = self.doc_chars;
        let save_status = self.save_status.clone();
        let mode = self.mode;
        let replace_status = self.replace_status.clone();
        let preview_zoom = self.preview_zoom;
        let table_wrap = self.table_wrap;
        let find_open = self.find_open;
        let files_truncated = self.files_truncated;
        let find_word = self.find_word;
        let find_case = self.find_case;
        let find_regex = self.find_regex;
        let muted = cx.theme().muted_foreground;
        let border = style::hairline(cx);
        let popover = style::card(cx);
        let popover_fg = cx.theme().popover_foreground;

        div()
            .size_full()
            .on_action(cx.listener(|this, _: &FindNote, window, cx| this.open_find(window, cx)))
            .on_action(cx.listener(|this, _: &CloseFind, _, cx| this.close_find(cx)))
            .on_action(cx.listener(|this, _: &SaveNote, _, cx| this.flush_pending(cx)))
            .on_action(cx.listener(|this, _: &SetModeLive, _, cx| this.set_mode(KbMode::Live, cx)))
            .on_action(
                cx.listener(|this, _: &SetModeSource, _, cx| this.set_mode(KbMode::Source, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SetModePreview, _, cx| this.set_mode(KbMode::Preview, cx)),
            )
            .on_action(cx.listener(|this, _: &CycleMode, _, cx| {
                let next = this.mode.next();
                this.set_mode(next, cx)
            }))
            .on_action(
                cx.listener(|this, _: &LocateSource, _, cx| this.locate_source_from_preview(cx)),
            )
            .child(
                h_flex()
                    .size_full()
                    .child(self.render_sidebar(
                        window,
                        cx,
                        border,
                        library_label,
                        library_roots,
                        current_root.clone(),
                        entity.clone(),
                        files_truncated,
                        tree_rows,
                        filtering,
                        reveal_current,
                        current.clone(),
                        find_query.clone(),
                        muted,
                    ))
                    .child(self.render_body(
                        cx,
                        entity,
                        current,
                        line_count,
                        char_count,
                        save_status,
                        mode,
                        replace_status,
                        current_root.clone(),
                        preview_zoom,
                        table_wrap,
                        find_open,
                        find_word,
                        find_case,
                        find_regex,
                        muted,
                        border,
                        popover,
                        popover_fg,
                    )),
            )
    }
}
