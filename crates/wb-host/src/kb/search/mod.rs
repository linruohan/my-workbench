//! 知识库正文搜索与文件内容缓存。

use super::*;
use std::collections::HashMap;

const MAX_SEARCH_BYTES: u64 = 512 * 1024;

/// ASCII 查询按字节做大小写不敏感匹配。UTF-8 里非 ASCII 字符的每个字节都
/// ≥ 0x80，所以 ASCII 连续字节只可能落在真正的 ASCII 字符上——直接在原文
/// 字节流上扫是安全的，不用为每行中文正文 `to_lowercase()` 分配一份副本。
fn ascii_ci_contains(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if hay.len() < needle.len() {
        return false;
    }
    let first = needle[0].to_ascii_lowercase();
    let last_start = hay.len() - needle.len();
    for start in 0..=last_start {
        if hay[start].to_ascii_lowercase() != first {
            continue;
        }
        if hay[start..start + needle.len()]
            .iter()
            .zip(needle)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return true;
        }
    }
    false
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let needle = needle_lower.as_bytes();
    if needle.is_ascii() {
        return ascii_ci_contains(haystack.as_bytes(), needle);
    }
    // 非 ASCII 查询要走 Unicode 折叠（折叠会改字节长度，不能按字节窗口比），
    // 调用方已经把小写化控制在每文件一次，这里只做一次 contains。
    haystack.to_lowercase().contains(needle_lower)
}

/// Query shape decided once per search: ASCII queries scan bytes, others need
/// the whole body folded to lowercase exactly once per file.
#[derive(Clone, Copy)]
struct QueryNeedle<'a> {
    lower: &'a str,
    ascii: bool,
}

impl<'a> QueryNeedle<'a> {
    fn new(lower: &'a str) -> Self {
        Self {
            lower,
            ascii: lower.is_ascii(),
        }
    }
}

fn trim_snippet(line: &str, max: usize) -> String {
    let t = line.trim();
    if t.chars().count() <= max {
        t.to_string()
    } else {
        format!("{}…", t.chars().take(max).collect::<String>())
    }
}

/// Scan text files under `root` for `query` (case-insensitive).
/// Returns at most one hit per file, capped by `max_hits`. Skips binaries/images.
pub fn search_kb_content(
    root: &Path,
    query: &str,
    max_files: usize,
    max_hits: usize,
) -> Result<Vec<KbSearchHit>> {
    search_kb_content_cancellable(root, query, max_files, max_hits, || false)
}

/// Same as [`search_kb_content`], but stops early once `should_stop` turns true.
/// Typing in the search box fires one scan per keystroke; superseded scans give up
/// instead of walking and reading the whole vault to the end.
pub fn search_kb_content_cancellable(
    root: &Path,
    query: &str,
    max_files: usize,
    max_hits: usize,
    should_stop: impl Fn() -> bool + Sync,
) -> Result<Vec<KbSearchHit>> {
    let entries = list_files_recursive(root, max_files)?;
    let mut stamps = HashMap::with_capacity(entries.len());
    let mut pairs = Vec::with_capacity(entries.len());
    for entry in entries {
        stamps.insert(entry.path.clone(), (entry.len, entry.mtime));
        pairs.push((entry.path, entry.relative));
    }
    Ok(search_kb_entries_with_stamps(
        &pairs,
        Some(&stamps),
        query,
        max_hits,
        should_stop,
    ))
}

/// One file's hit, or `None`. Body hits win over name-only hits, matching the
/// sequential scan this replaced.
fn match_entry(
    entry_path: &str,
    entry_relative: &str,
    stamp: Option<KbFileStamp>,
    needle: QueryNeedle<'_>,
) -> Option<KbSearchHit> {
    let path = Path::new(entry_path);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !is_text_extension(ext) {
        return None;
    }
    // 路径命中不再为每个文件 `to_lowercase()` 一份：ASCII 查询按字节比即可。
    let name_hit = contains_ignore_case(entry_relative, needle.lower);
    let name_only = || KbSearchHit {
        path: entry_path.to_string(),
        relative: entry_relative.to_string(),
        line: 0,
        snippet: entry_relative.to_string(),
    };
    // 列目录时已经带上了 `(len, mtime)`，热路径不再逐文件 stat；只有没带戳的
    // 老调用方（例如传裸路径列表）才回退一次。
    let stamp = stamp.or_else(|| {
        fs::metadata(path)
            .ok()
            .map(|m| (m.len(), m.modified().ok()))
    });
    let Some((len, mtime)) = stamp else {
        return name_hit.then(name_only);
    };
    if len > MAX_SEARCH_BYTES {
        return name_hit.then(name_only);
    }
    let Some(text) = cache::cached_text(path, len, mtime) else {
        return name_hit.then(name_only);
    };
    // 非 ASCII 查询整篇只折一次小写（折叠不改换行数），逐行直接 contains；
    // 片段仍然取自原文，避免把「小写副本」显示给用户。
    let folded = if needle.ascii {
        String::new()
    } else {
        text.to_lowercase()
    };
    let mut folded_lines = folded.lines();
    for (idx, line) in text.lines().enumerate() {
        let hit = if needle.ascii {
            contains_ignore_case(line, needle.lower)
        } else {
            folded_lines
                .next()
                .is_some_and(|folded_line| folded_line.contains(needle.lower))
        };
        if hit {
            return Some(KbSearchHit {
                path: entry_path.to_string(),
                relative: entry_relative.to_string(),
                line: idx + 1,
                snippet: trim_snippet(line, 80),
            });
        }
    }
    name_hit.then(name_only)
}

/// Small vaults gain nothing from threads (spawn cost ≈ read cost), and the
/// worker count is capped so a search never competes with the UI's own pools.
fn search_workers(len: usize) -> usize {
    if len < 64 {
        return 1;
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 3)
        .min(len)
}

/// Same scan as [`search_kb_content_cancellable`], but over a file list the
/// caller already has — the knowledge panel keeps one for wikilinks, so typing
/// in its search box no longer walks the whole vault once per keystroke.
/// Entries are `(absolute path, path relative to the vault root)`.
///
/// Files are matched in parallel once the list is large enough, and every body
/// goes through the process-wide cache, so successive queries only touch disk
/// for files that actually changed.
pub fn search_kb_entries_cancellable(
    entries: &[(String, String)],
    query: &str,
    max_hits: usize,
    should_stop: impl Fn() -> bool + Sync,
) -> Vec<KbSearchHit> {
    search_kb_entries_with_stamps(entries, None, query, max_hits, should_stop)
}

/// Same as [`search_kb_entries_cancellable`], but callers pass the `(len, mtime)`
/// recorded while listing the vault. That removes the per-file `metadata()` from the
/// hot path: a 2000-file vault costs ~90ms of `stat` calls alone on this machine.
/// Entries missing from `stamps` fall back to a single `stat`.
pub fn search_kb_indexed_cancellable(
    entries: &[(String, String)],
    stamps: &HashMap<String, KbFileStamp>,
    query: &str,
    max_hits: usize,
    should_stop: impl Fn() -> bool + Sync,
) -> Vec<KbSearchHit> {
    search_kb_entries_with_stamps(entries, Some(stamps), query, max_hits, should_stop)
}

fn search_kb_entries_with_stamps(
    entries: &[(String, String)],
    stamps: Option<&HashMap<String, KbFileStamp>>,
    query: &str,
    max_hits: usize,
    should_stop: impl Fn() -> bool + Sync,
) -> Vec<KbSearchHit> {
    let q = query.trim();
    if q.is_empty() || max_hits == 0 {
        return Vec::new();
    }
    let q_lower = q.to_lowercase();
    let needle = QueryNeedle::new(&q_lower);
    let stamp_of = |path: &str| stamps.and_then(|map| map.get(path).copied());
    let workers = search_workers(entries.len());
    if workers <= 1 {
        let mut hits = Vec::with_capacity(max_hits.min(32));
        for (entry_path, entry_relative) in entries {
            if hits.len() >= max_hits || should_stop() {
                break;
            }
            if let Some(hit) = match_entry(entry_path, entry_relative, stamp_of(entry_path), needle)
            {
                hits.push(hit);
            }
        }
        return hits;
    }
    let chunk = entries.len().div_ceil(workers);
    let stop = &should_stop;
    let mut found: Vec<(usize, KbSearchHit)> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for (index, slice) in entries.chunks(chunk).enumerate() {
            let base = index * chunk;
            handles.push(scope.spawn(move || {
                let mut local: Vec<(usize, KbSearchHit)> = Vec::new();
                for (offset, (entry_path, entry_relative)) in slice.iter().enumerate() {
                    if stop() || local.len() >= max_hits {
                        break;
                    }
                    if let Some(hit) =
                        match_entry(entry_path, entry_relative, stamp_of(entry_path), needle)
                    {
                        local.push((base + offset, hit));
                    }
                }
                local
            }));
        }
        for handle in handles {
            if let Ok(local) = handle.join() {
                found.extend(local);
            }
        }
    });
    // 恢复成文件列表顺序：命中上限截断之后，结果才和顺序扫描一致。
    found.sort_by_key(|(index, _)| *index);
    found
        .into_iter()
        .take(max_hits)
        .map(|(_, hit)| hit)
        .collect()
}

mod cache;

#[cfg(test)]
pub(in crate::kb) use cache::CACHE_REVALIDATE_AFTER;
pub use cache::invalidate_cached_body;
