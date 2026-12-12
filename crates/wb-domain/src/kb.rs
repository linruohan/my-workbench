//! Knowledge-base path helpers, extension whitelist, and wikilinks.

use std::collections::{HashMap, HashSet};

pub fn is_text_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "md" | "markdown"
            | "txt"
            | "json"
            | "jsonc"
            | "yaml"
            | "yml"
            | "toml"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "css"
            | "scss"
            | "html"
            | "xml"
            | "sh"
            | "ps1"
            | "bat"
            | "cmd"
            | "sql"
            | "ini"
            | "cfg"
            | "conf"
            | "log"
            | "csv"
    )
}

pub fn is_image_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
    )
}

pub fn is_kb_extension(ext: &str) -> bool {
    is_text_extension(ext) || is_image_extension(ext)
}

/// Extract `[[target]]` / `[[target|alias]]` targets (order preserved, deduped).
pub fn extract_wikilinks(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i + 3 < bytes.len() {
        if bytes[i] == b'[' && bytes[i + 1] == b'[' {
            if let Some(end) = body[i + 2..].find("]]") {
                let inner = &body[i + 2..i + 2 + end];
                let target = inner.split('|').next().unwrap_or(inner).trim();
                if !target.is_empty() {
                    let (note, heading) = split_wikilink_target(target);
                    let mut key = normalize_wikilink_key(note);
                    if let Some(heading) = heading {
                        key.push('#');
                        key.push_str(&heading.to_ascii_lowercase());
                    }
                    if !key.is_empty() && seen.insert(key) {
                        out.push(target.to_string());
                    }
                }
                i += 2 + end + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

pub fn normalize_wikilink_key(raw: &str) -> String {
    let (note, _) = split_wikilink_target(raw);
    let t = note.replace('\\', "/");
    let t = t.trim_start_matches("./");
    let without_ext = strip_md_ext(t);
    without_ext.to_ascii_lowercase()
}

/// Split `note`, `note#Heading`, or `#Heading` into (path, heading).
pub fn split_wikilink_target(target: &str) -> (&str, Option<&str>) {
    let t = target.trim();
    match t.split_once('#') {
        Some((note, heading)) => {
            let heading = heading.trim();
            (
                note.trim(),
                if heading.is_empty() {
                    None
                } else {
                    Some(heading)
                },
            )
        }
        None => (t, None),
    }
}

fn strip_md_ext(s: &str) -> &str {
    let lower = s.to_ascii_lowercase();
    if let Some(stripped) = lower
        .strip_suffix(".md")
        .or_else(|| lower.strip_suffix(".markdown"))
    {
        &s[..stripped.len()]
    } else {
        s
    }
}

/// Matching keys for a vault-relative path (stem, relative without ext, basename).
pub fn wikilink_keys_for_relative(relative: &str) -> Vec<String> {
    let rel = relative.replace('\\', "/");
    let mut keys = Vec::new();
    let mut push = |s: &str| {
        let n = normalize_wikilink_key(s);
        if !n.is_empty() && !keys.contains(&n) {
            keys.push(n);
        }
    };
    push(&rel);
    if let Some(stem) = std::path::Path::new(&rel)
        .file_stem()
        .and_then(|s| s.to_str())
    {
        push(stem);
    }
    if let Some(name) = std::path::Path::new(&rel)
        .file_name()
        .and_then(|s| s.to_str())
    {
        push(name);
    }
    keys
}

/// Resolve a wikilink target to an absolute path. `files` is `(abs_path, relative)`.
pub fn resolve_wikilink<'a>(target: &str, files: &'a [(String, String)]) -> Option<&'a str> {
    let (note, _) = split_wikilink_target(target);
    let want = normalize_wikilink_key(note);
    if want.is_empty() {
        return None;
    }
    // Prefer exact relative / stem match; first hit wins (stable file order).
    let mut stem_hit: Option<&str> = None;
    for (abs, rel) in files {
        let keys = wikilink_keys_for_relative(rel);
        if keys.iter().any(|k| k == &want) {
            // Prefer full relative equality over bare stem when possible.
            if normalize_wikilink_key(rel) == want {
                return Some(abs.as_str());
            }
            if stem_hit.is_none() {
                stem_hit = Some(abs.as_str());
            }
        }
    }
    stem_hit
}

/// `[[链接]]` 解析索引。
///
/// [`resolve_wikilink`] 每次线性扫全部文件并给每个文件生成一组临时 `String`；
/// 知识库在「每次按键」和「反向链接扫描」两条路径上都要反复解析，2000 篇 ×
/// 30 个链接就是 6 万次分配。这里在文件列表变化时建一次哈希表，之后 O(1)。
///
/// 胜负规则与 `resolve_wikilink` 完全一致：完整相对路径命中优先于裸文件名／
/// 目录后缀，同级命中取文件列表里第一个。
#[derive(Default)]
pub struct WikilinkIndex {
    /// 规范化后的完整相对路径 → 绝对路径。
    exact: HashMap<String, String>,
    /// 文件名 / 带扩展名 / 目录后缀等其它键 → 第一个命中的绝对路径。
    loose: HashMap<String, String>,
}

impl WikilinkIndex {
    pub fn build(files: &[(String, String)]) -> Self {
        let mut index = Self::default();
        for (abs, rel) in files {
            let exact = normalize_wikilink_key(rel);
            if !exact.is_empty() {
                index.exact.entry(exact).or_insert_with(|| abs.clone());
            }
            for key in wikilink_keys_for_relative(rel) {
                index.loose.entry(key).or_insert_with(|| abs.clone());
            }
        }
        index
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.loose.is_empty()
    }

    pub fn resolve(&self, target: &str) -> Option<&str> {
        let (note, _) = split_wikilink_target(target);
        let want = normalize_wikilink_key(note);
        if want.is_empty() {
            return None;
        }
        self.exact
            .get(&want)
            .or_else(|| self.loose.get(&want))
            .map(String::as_str)
    }
}

/// Whether `body` contains a wikilink that resolves to `target_abs` given `files`.
pub fn body_links_to(body: &str, target_abs: &str, files: &[(String, String)]) -> bool {
    let index = WikilinkIndex::build(files);
    body_links_to_indexed(body, target_abs, &index)
}

/// Same as [`body_links_to`] but reuses a prebuilt index（扫描反向链接时
/// 对每篇笔记都建一次索引等于把 O(文件²) 又做了一遍）。
pub fn body_links_to_indexed(body: &str, target_abs: &str, index: &WikilinkIndex) -> bool {
    let target_norm = target_abs.replace('\\', "/").to_ascii_lowercase();
    for link in extract_wikilinks(body) {
        if let Some(resolved) = index.resolve(&link) {
            if resolved.replace('\\', "/").to_ascii_lowercase() == target_norm {
                return true;
            }
        }
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindFlags {
    pub whole_word: bool,
    pub match_case: bool,
    pub regex: bool,
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_word_bounded(text: &str, start: usize, end: usize) -> bool {
    let before_ok = text[..start]
        .chars()
        .next_back()
        .is_none_or(|ch| !is_word_char(ch));
    let after_ok = text[end..]
        .chars()
        .next()
        .is_none_or(|ch| !is_word_char(ch));
    before_ok && after_ok
}

fn match_len_at(hay: &str, needle: &str, match_case: bool) -> Option<usize> {
    if match_case {
        return hay.starts_with(needle).then_some(needle.len());
    }
    let mut hay_chars = hay.chars();
    let mut consumed = 0usize;
    for needle_ch in needle.chars() {
        let hay_ch = hay_chars.next()?;
        if hay_ch.to_lowercase().ne(needle_ch.to_lowercase()) {
            return None;
        }
        consumed += hay_ch.len_utf8();
    }
    Some(consumed)
}

/// Byte ranges of `needle` in `text`.
pub fn find_spans(
    text: &str,
    needle: &str,
    flags: FindFlags,
) -> Result<Vec<(usize, usize)>, String> {
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    if flags.regex {
        let re = regex::RegexBuilder::new(needle)
            .case_insensitive(!flags.match_case)
            .build()
            .map_err(|err| format!("正则无效: {err}"))?;
        let mut out = Vec::new();
        for found in re.find_iter(text) {
            if !flags.whole_word || is_word_bounded(text, found.start(), found.end()) {
                out.push((found.start(), found.end()));
            }
        }
        return Ok(out);
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        if let Some(len) = match_len_at(&text[i..], needle, flags.match_case) {
            let end = i + len;
            if !flags.whole_word || is_word_bounded(text, i, end) {
                out.push((i, end));
                i = end.max(i + 1);
                continue;
            }
        }
        i += text[i..]
            .chars()
            .next()
            .map(|ch| ch.len_utf8())
            .unwrap_or(1);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md_is_text() {
        assert!(is_kb_extension("md"));
        assert!(is_image_extension("PNG"));
    }

    #[test]
    fn extracts_wikilinks_with_alias() {
        let links = extract_wikilinks("见 [[Foo|显示名]] 与 [[bar/Baz]] 再 [[Foo]]");
        assert_eq!(links, vec!["Foo", "bar/Baz"]);
        assert_eq!(
            extract_wikilinks("[[Foo#A]] 与 [[#Here]] 再 [[Foo#B]]"),
            vec!["Foo#A", "#Here", "Foo#B"]
        );
    }

    #[test]
    fn resolves_by_stem_and_relative() {
        let files = vec![
            ("C:/vault/notes/Foo.md".into(), "notes/Foo.md".into()),
            ("C:/vault/Bar.md".into(), "Bar.md".into()),
        ];
        assert_eq!(
            resolve_wikilink("Foo", &files),
            Some("C:/vault/notes/Foo.md")
        );
        assert_eq!(
            resolve_wikilink("notes/Foo", &files),
            Some("C:/vault/notes/Foo.md")
        );
        assert_eq!(resolve_wikilink("Bar.md", &files), Some("C:/vault/Bar.md"));
        assert_eq!(
            resolve_wikilink("Foo#Heading", &files),
            Some("C:/vault/notes/Foo.md")
        );
        assert_eq!(split_wikilink_target("#Heading"), ("", Some("Heading")));
        assert_eq!(
            split_wikilink_target("Foo#A section"),
            ("Foo", Some("A section"))
        );
        assert!(resolve_wikilink("missing", &files).is_none());
    }

    #[test]
    fn wikilink_index_matches_linear_resolution() {
        let files = vec![
            (
                "C:/vault/notes/deep/Foo.md".into(),
                "notes/deep/Foo.md".into(),
            ),
            ("C:/vault/notes/Foo.md".into(), "notes/Foo.md".into()),
            ("C:/vault/Bar.md".into(), "Bar.md".into()),
            ("C:/vault/dup/Foo.md".into(), "dup/Foo.md".into()),
        ];
        let index = WikilinkIndex::build(&files);
        for target in [
            "Foo",
            "foo",
            "notes/Foo",
            "notes/Foo.md",
            "Bar",
            "Bar.md",
            "dup/Foo#Heading",
            "missing",
            "",
        ] {
            assert_eq!(
                index.resolve(target),
                resolve_wikilink(target, &files),
                "target={target}"
            );
        }
        // 完整相对路径优先于裸文件名：即使 `Foo` 第一个命中在 `deep/` 下。
        assert_eq!(index.resolve("notes/Foo"), Some("C:/vault/notes/Foo.md"));
        assert!(WikilinkIndex::build(&[]).is_empty());
    }

    /// 跑法：`cargo test -p wb-domain --lib bench_wikilink -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_wikilink_index_2000_files() {
        let files: Vec<(String, String)> = (0..2000)
            .map(|i| (format!("C:/vault/n{i}.md"), format!("notes/n{i}.md")))
            .collect();
        // 30 个链接：模拟正文里一篇笔记的出链数量。
        let links: Vec<String> = (0..30).map(|i| format!("n{}", i * 37)).collect();

        let started = std::time::Instant::now();
        let linear: Vec<Option<String>> = links
            .iter()
            .map(|link| resolve_wikilink(link, &files).map(str::to_string))
            .collect();
        let linear_cost = started.elapsed();

        let started = std::time::Instant::now();
        let index = WikilinkIndex::build(&files);
        let build_cost = started.elapsed();
        let indexed: Vec<Option<String>> = links
            .iter()
            .map(|link| index.resolve(link).map(str::to_string))
            .collect();
        let indexed_cost = started.elapsed();

        assert_eq!(linear, indexed);
        println!(
            "bench domain/wikilink 2000 files x 30 links: linear={linear_cost:?} index_build={build_cost:?} indexed={indexed_cost:?}"
        );
    }

    #[test]
    fn body_links_to_target() {
        let files = vec![("C:/v/A.md".into(), "A.md".into())];
        assert!(body_links_to("link [[A]] here", "C:/v/A.md", &files));
        assert!(!body_links_to("no link", "C:/v/A.md", &files));
    }

    #[test]
    fn find_spans_respects_word_and_case() {
        let flags = FindFlags {
            whole_word: true,
            match_case: false,
            regex: false,
        };
        let spans = find_spans("Note notes NOTE", "note", flags).unwrap();
        assert_eq!(spans, vec![(0, 4), (11, 15)]);
    }
}
