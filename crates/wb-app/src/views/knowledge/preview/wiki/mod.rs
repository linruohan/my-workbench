//! 知识库预览：`[[链接]]`、反链与标题定位。

use super::*;

pub(in crate::views::knowledge) fn scan_backlinks(
    current_abs: &str,
    files: &[(String, String)],
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // 索引建一次：否则每篇笔记的 `body_links_to` 都要重新扫全文并生成键。
    let index = WikilinkIndex::build(files);
    for (abs, rel) in files {
        if abs == current_abs {
            continue;
        }
        let is_md = Path::new(abs)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| {
                let e = e.to_ascii_lowercase();
                e == "md" || e == "markdown"
            });
        if !is_md {
            continue;
        }
        if out.len() >= 40 {
            break;
        }
        let Ok(text) = read_text(Path::new(abs)) else {
            continue;
        };
        if body_links_to_indexed(&text, current_abs, &index) {
            out.push((abs.clone(), rel.clone()));
        }
    }
    out
}

pub(in crate::views::knowledge) fn wikilinks_for_preview_in(
    body: &str,
    files: &[(String, String)],
) -> String {
    let mut out = String::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 3 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            if let Some(rel) = body[i + 2..].find("]]") {
                let inner = &body[i + 2..i + 2 + rel];
                let target = inner.split('|').next().unwrap_or(inner).trim();
                let label = inner.split('|').nth(1).unwrap_or(target).trim();
                if !target.is_empty() {
                    let bang = i > 0 && bytes[i - 1] == b'!';
                    let is_image = Path::new(target)
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(is_image_extension);
                    if is_image && bang {
                        out.pop();
                        out.push_str("![");
                        out.push_str(label);
                        out.push_str("](");
                        out.push_str(&markdown_image_dest(target));
                        out.push(')');
                    } else {
                        if bang {
                            out.pop();
                            out.push_str(&wiki_embed_for_preview(target, label, files));
                        } else {
                            out.push('[');
                            out.push_str(label);
                            out.push_str("](");
                            out.push_str(&wiki_href(target));
                            out.push(')');
                        }
                    }
                    i = i + 2 + rel + 2;
                    continue;
                }
            }
        }
        let ch = body[i..].chars().next().unwrap();
        let len = ch.len_utf8();
        out.push(ch);
        i += len;
    }
    out
}

pub(in crate::views::knowledge) fn wiki_embed_for_preview(
    target: &str,
    label: &str,
    files: &[(String, String)],
) -> String {
    let href = wiki_href(target);
    let header = format!("[{label}]({href})");
    let (note, heading) = split_wikilink_target(target);
    let Some(path) = resolve_wikilink(note, files) else {
        return header;
    };
    let Ok(text) = read_text(Path::new(path)) else {
        return header;
    };
    let excerpt = note_excerpt(&text, heading);
    let mut out = String::from("\n\n> [!quote] ");
    out.push_str(&header);
    out.push('\n');
    if excerpt.is_empty() {
        out.push_str(">\n\n");
        return out;
    }
    for line in excerpt.lines() {
        out.push_str("> ");
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    out
}

pub(in crate::views::knowledge) fn note_excerpt(body: &str, heading: Option<&str>) -> String {
    let body = skip_yaml_frontmatter(body);
    let mut lines = body.lines();
    if let Some(heading) = heading {
        let want = heading_slug(heading);
        let mut found = false;
        for line in lines.by_ref() {
            if let Some(text) = atx_heading_text(line) {
                if text.eq_ignore_ascii_case(heading) || heading_slug(text) == want {
                    found = true;
                    break;
                }
            }
        }
        if !found {
            return String::new();
        }
    }
    let mut out = String::new();
    let mut kept = 0usize;
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("![[") {
            continue;
        }
        if kept >= 8 {
            break;
        }
        let line = strip_task_marker(line);
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line.trim_end());
        kept += 1;
    }
    out
}

pub(in crate::views::knowledge) fn skip_yaml_frontmatter(body: &str) -> &str {
    let rest = match body.strip_prefix("---\n") {
        Some(rest) => rest,
        None => match body.strip_prefix("---\r\n") {
            Some(rest) => rest,
            None => return body,
        },
    };
    if let Some(end) = rest.find("\n---") {
        let after = &rest[end + 4..];
        return after
            .strip_prefix('\n')
            .or_else(|| after.strip_prefix("\r\n"))
            .unwrap_or(after);
    }
    body
}

pub(in crate::views::knowledge) fn strip_task_marker(line: &str) -> String {
    let mut s = line.to_string();
    for marker in ["- [ ] ", "- [x] ", "- [X] "] {
        if let Some(i) = s.find(marker) {
            s.replace_range(i..i + marker.len(), "- ");
            break;
        }
    }
    s
}

pub(in crate::views::knowledge) fn preview_markdown_in(
    body: &str,
    files: &[(String, String)],
) -> String {
    highlights_for_preview(&wikilinks_for_preview_in(body, files))
}

mod heading;
mod href;

pub(in crate::views::knowledge) use heading::*;
pub(in crate::views::knowledge) use href::*;
