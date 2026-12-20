//! 知识库查找替换。

use super::*;

impl KnowledgePane {
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        self.sync_editor_search(cx);
        let handle = self.find.read(cx).focus_handle(cx).clone();
        handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_find(&mut self, cx: &mut Context<Self>) {
        if self.find_open {
            self.find_open = false;
        }
        self.editor.update(cx, |editor, cx| editor.close_search(cx));
        cx.notify();
    }

    /// Highlight plain-text matches in the editor. Word and regex searches stay
    /// on the custom matcher, which the built-in highlighter does not cover.
    pub(super) fn sync_editor_search(&mut self, cx: &mut Context<Self>) {
        let query = self.find.read(cx).value().to_string();
        let plain = self.find_open && !query.is_empty() && !self.find_word && !self.find_regex;
        if !plain {
            self.editor.update(cx, |editor, cx| editor.close_search(cx));
            return;
        }
        let case_insensitive = !self.find_case;
        self.editor.update(cx, |editor, cx| {
            editor.set_search_query(query, case_insensitive, cx)
        });
    }

    pub(super) fn find_flags(&self) -> FindFlags {
        FindFlags {
            whole_word: self.find_word,
            match_case: self.find_case,
            regex: self.find_regex,
        }
    }

    pub(super) fn find_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        let cursor = self.editor.read(cx).selected_range().end;
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => self.replace_status = err,
            Ok(spans) if spans.is_empty() => self.replace_status = "未找到".into(),
            Ok(spans) => {
                let ix = spans
                    .iter()
                    .position(|(start, _)| *start >= cursor)
                    .unwrap_or(0);
                let (start, end) = spans[ix];
                self.editor.update(cx, |input, cx| {
                    input.set_selected_range(start..end, cx);
                });
                self.replace_status = format!("第 {}/{} 处", ix + 1, spans.len());
            }
        }
        let _ = window;
        cx.notify();
    }

    pub(super) fn find_prev(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        let cursor = self.editor.read(cx).selected_range().start;
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => self.replace_status = err,
            Ok(spans) if spans.is_empty() => self.replace_status = "未找到".into(),
            Ok(spans) => {
                let ix = spans
                    .iter()
                    .rposition(|(start, _)| *start < cursor)
                    .unwrap_or(spans.len() - 1);
                let (start, end) = spans[ix];
                self.editor.update(cx, |input, cx| {
                    input.set_selected_range(start..end, cx);
                });
                self.replace_status = format!("第 {}/{} 处", ix + 1, spans.len());
            }
        }
        let _ = window;
        cx.notify();
    }

    pub(super) fn replace_once(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        let replacement = self.replace.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        let selected = self.editor.read(cx).selected_range();
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => {
                self.replace_status = err;
                cx.notify();
            }
            Ok(spans) => {
                let hit = spans
                    .iter()
                    .copied()
                    .find(|(start, end)| *start == selected.start && *end == selected.end)
                    .or_else(|| {
                        let cursor = selected.end;
                        spans
                            .iter()
                            .copied()
                            .find(|(start, _)| *start >= cursor)
                            .or_else(|| spans.first().copied())
                    });
                let Some((start, end)) = hit else {
                    self.replace_status = "未找到".into();
                    cx.notify();
                    return;
                };
                let mut next = String::with_capacity(text.len());
                next.push_str(&text[..start]);
                next.push_str(&replacement);
                next.push_str(&text[end..]);
                let caret = start + replacement.len();
                self.editor.update(cx, |input, cx| {
                    input.set_value(&next, window, cx);
                    input.set_selected_range(caret..caret, cx);
                });
                self.save_current(&next, cx);
                self.replace_status = "已替换 1 处".into();
                cx.notify();
            }
        }
    }

    pub(super) fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        let replacement = self.replace.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => {
                self.replace_status = err;
                cx.notify();
            }
            Ok(spans) if spans.is_empty() => {
                self.replace_status = "未找到".into();
                cx.notify();
            }
            Ok(spans) => {
                let count = spans.len();
                let mut next = String::with_capacity(text.len());
                let mut last = 0;
                for (start, end) in spans {
                    next.push_str(&text[last..start]);
                    next.push_str(&replacement);
                    last = end;
                }
                next.push_str(&text[last..]);
                self.editor.update(cx, |input, cx| {
                    input.set_value(&next, window, cx);
                });
                self.save_current(&next, cx);
                self.replace_status = format!("已全部替换 {count} 处");
                cx.notify();
            }
        }
    }
}
