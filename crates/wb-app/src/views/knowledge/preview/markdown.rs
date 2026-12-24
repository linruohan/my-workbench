//! 知识库预览：高亮、任务勾选与冲突副本路径。

use super::*;

/// Obsidian `==highlight==` is not CommonMark; render it as `<mark>`.
pub(in crate::views::knowledge) fn highlights_for_preview(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut i = 0usize;
    let mut in_fence = false;
    while i < bytes.len() {
        if (i == 0 || bytes[i - 1] == b'\n') && body[i..].starts_with("```") {
            in_fence = !in_fence;
            out.push_str("```");
            i += 3;
            continue;
        }
        if in_fence {
            let ch = body[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if bytes[i] == b'`' {
            out.push('`');
            i += 1;
            while i < bytes.len() && bytes[i] != b'`' && bytes[i] != b'\n' {
                let ch = body[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
            if i < bytes.len() && bytes[i] == b'`' {
                out.push('`');
                i += 1;
            }
            continue;
        }
        if body[i..].starts_with("==")
            && let Some(rel) = body[i + 2..].find("==")
        {
            let inner = &body[i + 2..i + 2 + rel];
            if !inner.is_empty() && !inner.contains('\n') {
                out.push_str("<mark>");
                out.push_str(&escape_html(inner));
                out.push_str("</mark>");
                i += 4 + rel;
                continue;
            }
        }
        let ch = body[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(in crate::views::knowledge) fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(in crate::views::knowledge) fn task_checkbox_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let indent = content.len() - content.trim_start().len();
        let trimmed = &content[indent..];
        let rest = trimmed.as_bytes();
        let mut j = 0usize;
        let listed = if !rest.is_empty() && matches!(rest[0], b'*' | b'-' | b'+') {
            j = 1;
            true
        } else if rest.first().is_some_and(u8::is_ascii_digit) {
            while j < rest.len() && rest[j].is_ascii_digit() {
                j += 1;
            }
            if j < rest.len() && matches!(rest[j], b'.' | b')') {
                j += 1;
                true
            } else {
                false
            }
        } else {
            false
        };
        if listed {
            while j < rest.len() && (rest[j] == b' ' || rest[j] == b'\t') {
                j += 1;
            }
            if j + 2 < rest.len()
                && rest[j] == b'['
                && matches!(rest[j + 1], b' ' | b'x' | b'X')
                && rest[j + 2] == b']'
            {
                let start = offset + indent + j;
                ranges.push(start..start + 3);
            }
        }
        offset += line.len();
    }
    ranges
}

pub(in crate::views::knowledge) fn apply_preview_task_toggle(
    source: &str,
    preview: &str,
    marker: std::ops::Range<usize>,
    checked: bool,
) -> Option<String> {
    let replacement = if checked { "[x]" } else { "[ ]" };
    let preview_ranges = task_checkbox_ranges(preview);
    let index = preview_ranges.iter().position(|range| range == &marker)?;
    let source_range = task_checkbox_ranges(source).into_iter().nth(index)?;
    let old = source.get(source_range.clone())?;
    if old != "[ ]" && !old.eq_ignore_ascii_case("[x]") {
        return None;
    }
    let mut next = String::with_capacity(source.len());
    next.push_str(&source[..source_range.start]);
    next.push_str(replacement);
    next.push_str(&source[source_range.end..]);
    Some(next)
}

pub(in crate::views::knowledge) fn kb_toggle_task(
    entity: &WeakEntity<KnowledgePane>,
    event: &TaskToggleEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(view) = entity.upgrade() else {
        return;
    };
    view.update(cx, |this, cx| {
        let source = this.editor.read(cx).value().to_string();
        if this.preview_markdown.is_empty() {
            return;
        }
        let preview = this.preview_markdown.clone();
        let Some(next) =
            apply_preview_task_toggle(&source, &preview, event.marker_range(), event.checked())
        else {
            return;
        };
        this.editor.update(cx, |input, cx| {
            input.set_value(&next, window, cx);
        });
        this.save_current(&next, cx);
        this.preview_dirty = true;
        this.rebuild_preview_async(cx);
        cx.notify();
    });
}

/// 外部改过同一文件时，把手上这版存成同目录的 `*.conflict-<时间戳>.md`，
/// 不直接覆盖别人的修改。
pub(in crate::views::knowledge) fn conflict_path(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "note".into());
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "md".into());
    let stamp = format_local_stamp(now_ms());
    path.with_file_name(format!("{stem}.conflict-{stamp}.{ext}"))
}
