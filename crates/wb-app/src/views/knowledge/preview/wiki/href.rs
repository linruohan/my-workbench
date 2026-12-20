//! wiki 链接地址与提示。

use super::*;

pub(in crate::views::knowledge) fn wiki_href(target: &str) -> String {
    let (note, heading) = split_wikilink_target(target);
    let mut href = format!("wiki:///{}", percent_encode_wiki(note));
    if let Some(heading) = heading {
        href.push('#');
        href.push_str(&percent_encode_wiki(heading));
    }
    href
}

pub(in crate::views::knowledge) fn parse_wiki_href(url: &str) -> Option<(String, Option<String>)> {
    let rest = url.strip_prefix("wiki:///")?;
    let (note, heading) = split_wikilink_target(rest);
    Some((
        percent_decode_wiki(note),
        heading.map(percent_decode_wiki).filter(|s| !s.is_empty()),
    ))
}

pub(in crate::views::knowledge) fn percent_encode_wiki(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(in crate::views::knowledge) fn percent_decode_wiki(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(in crate::views::knowledge) fn wiki_link_tooltip(
    url: &str,
    entity: &WeakEntity<KnowledgePane>,
    cx: &App,
) -> String {
    let Some((note, heading)) = parse_wiki_href(url) else {
        return url.to_string();
    };
    let Some(view) = entity.upgrade() else {
        return url.to_string();
    };
    let this = view.read(cx);
    let heading_s = heading
        .as_deref()
        .map(|h| format!(" → {h}"))
        .unwrap_or_default();
    let resolved = if note.is_empty() {
        this.current.clone()
    } else {
        resolve_wikilink(&note, &this.files).map(str::to_string)
    };
    match resolved {
        Some(path) => {
            let rel = this
                .files
                .iter()
                .find(|(abs, _)| abs == &path)
                .map(|(_, rel)| rel.as_str())
                .unwrap_or(path.as_str());
            format!("{rel}{heading_s}")
        }
        None => {
            if note.is_empty() {
                format!("未找到{heading_s}")
            } else {
                format!("未找到：{note}{heading_s}")
            }
        }
    }
}
