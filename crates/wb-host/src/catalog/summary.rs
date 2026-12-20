//! 技能摘要与 frontmatter。

use super::SUMMARY_CHARS;
use std::fs;
use std::path::Path;

pub(in crate::catalog) fn read_summary(path: &Path) -> String {
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    if let Some(desc) = frontmatter_description(&text)
        && !desc.is_empty()
    {
        return clip(&desc, SUMMARY_CHARS);
    }
    let body = body_after_frontmatter(&text);
    let line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .unwrap_or("");
    clip(line, SUMMARY_CHARS)
}

fn frontmatter_description(text: &str) -> Option<String> {
    let rest = text
        .strip_prefix("---\r\n")
        .or_else(|| text.strip_prefix("---\n"))?;
    let end = rest.find("\n---")?;
    let front = &rest[..end];
    let mut lines = front.lines();
    while let Some(line) = lines.next() {
        let Some(value) = line.trim().strip_prefix("description:") else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() || is_yaml_block(value) {
            return join_block(&mut lines);
        }
        let value = value.trim_matches('"').trim_matches('\'');
        if value.is_empty() {
            return None;
        }
        return Some(value.to_string());
    }
    None
}

fn is_yaml_block(value: &str) -> bool {
    matches!(value, ">" | "|" | ">-" | "|-" | ">+" | "|+")
}

fn join_block<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Option<String> {
    let mut parts = Vec::new();
    for next in lines {
        if next.starts_with(' ') || next.starts_with('\t') {
            let piece = next.trim();
            if !piece.is_empty() {
                parts.push(piece);
            }
        } else if next.trim().is_empty() {
            continue;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn body_after_frontmatter(text: &str) -> &str {
    let Some(rest) = text
        .strip_prefix("---\r\n")
        .or_else(|| text.strip_prefix("---\n"))
    else {
        return text;
    };
    let Some(end) = rest.find("\n---") else {
        return text;
    };
    rest[end + 4..].trim_start_matches(['\r', '\n'])
}

fn clip(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}
