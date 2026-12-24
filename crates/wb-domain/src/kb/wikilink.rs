//! 双链提取、规范化与解析。

use std::collections::{HashMap, HashSet};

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
#[derive(Clone, Default)]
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
