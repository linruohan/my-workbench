//! Markdown 标题定位。

pub(in crate::views::knowledge) fn markdown_heading_range(
    markdown: &str,
    fragment: &str,
) -> Option<std::ops::Range<usize>> {
    let want = fragment.trim();
    if want.is_empty() {
        return None;
    }
    let want_slug = heading_slug(want);
    let mut start = 0usize;
    while start <= markdown.len() {
        let rest = &markdown[start..];
        let nl = rest.find('\n').unwrap_or(rest.len());
        let line = rest[..nl].strip_suffix('\r').unwrap_or(&rest[..nl]);
        if let Some(text) = atx_heading_text(line) {
            if text.eq_ignore_ascii_case(want) || heading_slug(text) == want_slug {
                return Some(start..start + line.len());
            }
        }
        if nl == rest.len() {
            break;
        }
        start += nl + 1;
    }
    None
}

pub(in crate::views::knowledge) fn atx_heading_text(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = &t[hashes..];
    let rest = after
        .strip_prefix(' ')
        .or_else(|| after.strip_prefix('\t'))?;
    Some(rest.trim_end_matches('#').trim())
}

pub(in crate::views::knowledge) fn heading_slug(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.trim().chars() {
        if ch.is_whitespace() || ch == '_' {
            if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        } else if ch.is_alphanumeric() || ch == '-' {
            for c in ch.to_lowercase() {
                out.push(c);
            }
            prev_dash = ch == '-';
        }
    }
    out.trim_matches('-').to_string()
}
