//! 知识库正文缓存。

use super::MAX_SEARCH_BYTES;
use super::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// One cached file body, validated against the `(len, mtime)` it was read at.
struct CachedBody {
    len: u64,
    mtime: Option<SystemTime>,
    text: Arc<str>,
    /// Monotonic stamp of the last hit/insert, used for eviction.
    used: u64,
    /// When the body was last confirmed against the filesystem. A listing stamp can
    /// go stale while the list stays open (an external editor saved the file), so a
    /// cached body is trusted without a `stat` only for this long.
    verified: Instant,
    bytes: usize,
}

#[derive(Default)]
struct TextCache {
    map: HashMap<PathBuf, CachedBody>,
    bytes: usize,
    tick: u64,
}

/// Caps what the search cache can cost in RAM. 64MB / 10k files is sized to hold a
/// whole personal vault: at 2048 files a 5000-note vault thrashed — every search
/// evicted the half it had just cached, so the hot path degenerated into a full
/// re-read (836ms instead of 4ms, measured 2026-12-12).
const TEXT_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;
const TEXT_CACHE_MAX_FILES: usize = 10_000;

/// 列表戳只在这么久的窗口内被无条件信任：列表可能开着一直不刷新，而外部编辑器
/// 直接改盘上的文件。超过窗口的命中先 stat 校验一次，内容没变仍然不读盘。
pub(in crate::kb) const CACHE_REVALIDATE_AFTER: Duration = Duration::from_secs(2);

fn text_cache() -> &'static Mutex<TextCache> {
    static CACHE: OnceLock<Mutex<TextCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(TextCache::default()))
}

fn cached_body(
    path: &Path,
    len: u64,
    mtime: Option<SystemTime>,
    younger_than: Option<Duration>,
) -> Option<Arc<str>> {
    let mut guard = text_cache().lock().unwrap_or_else(|e| e.into_inner());
    guard.tick = guard.tick.wrapping_add(1);
    let tick = guard.tick;
    let fresh_enough =
        |body: &CachedBody| younger_than.is_none_or(|max_age| body.verified.elapsed() <= max_age);
    if guard
        .map
        .get(path)
        .is_some_and(|body| body.len == len && body.mtime == mtime && fresh_enough(body))
    {
        if let Some(body) = guard.map.get_mut(path) {
            body.used = tick;
            return Some(body.text.clone());
        }
    }
    // 内容变了（或时间戳精度骗过了我们）：旧副本立刻扔掉，别跟着新内容一起攒内存。
    if let Some(stale) = guard.map.remove(path) {
        guard.bytes = guard.bytes.saturating_sub(stale.bytes);
    }
    None
}

fn store_body(path: &Path, len: u64, mtime: Option<SystemTime>, text: Arc<str>) {
    let mut guard = text_cache().lock().unwrap_or_else(|e| e.into_inner());
    guard.tick = guard.tick.wrapping_add(1);
    let tick = guard.tick;
    if let Some(stale) = guard.map.remove(path) {
        guard.bytes = guard.bytes.saturating_sub(stale.bytes);
    }
    guard.bytes += text.len();
    guard.map.insert(
        path.to_path_buf(),
        CachedBody {
            len,
            mtime,
            bytes: text.len(),
            text,
            used: tick,
            verified: Instant::now(),
        },
    );
    while guard.map.len() > TEXT_CACHE_MAX_FILES || guard.bytes > TEXT_CACHE_MAX_BYTES {
        let Some(oldest) = guard
            .map
            .iter()
            .min_by_key(|(_, body)| body.used)
            .map(|(key, _)| key.clone())
        else {
            break;
        };
        if let Some(dropped) = guard.map.remove(&oldest) {
            guard.bytes = guard.bytes.saturating_sub(dropped.bytes);
        }
    }
}

/// Forget one file's cached body. `write_text` calls this after saving, so the
/// next search sees the new content instead of waiting for the mtime to change.
pub fn invalidate_cached_body(path: &Path) {
    let mut guard = text_cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dropped) = guard.map.remove(path) {
        guard.bytes = guard.bytes.saturating_sub(dropped.bytes);
    }
}

/// Read a file through the cache: a keystroke-per-query search then costs one
/// disk read per file instead of one per keystroke. `len` / `mtime` come from the
/// directory listing, so a fresh listing means a cache hit never touches the
/// filesystem; a listing that may have gone stale costs one `stat` per file
/// (see [`CACHE_REVALIDATE_AFTER`]).
pub(super) fn cached_text(path: &Path, len: u64, mtime: Option<SystemTime>) -> Option<Arc<str>> {
    if let Some(hit) = cached_body(path, len, mtime, Some(CACHE_REVALIDATE_AFTER)) {
        return Some(hit);
    }
    // 列表戳可能已经旧了（列表开着时被外部编辑器改过）：stat 一次拿最新戳，
    // 命中就还是零读盘。静默期的首次搜索每文件最多一次 stat，打字期间则没有。
    let meta = fs::metadata(path).ok()?;
    let fresh_len = meta.len();
    if fresh_len > MAX_SEARCH_BYTES {
        return None;
    }
    let fresh_mtime = meta.modified().ok();
    if let Some(hit) = cached_body(path, fresh_len, fresh_mtime, None) {
        return Some(hit);
    }
    let text = read_text(path).ok()?;
    let body: Arc<str> = Arc::from(text.as_str());
    // 读完之后再取一次新鲜戳落缓存：列目录的戳可能比内容旧几毫秒，用旧戳记
    // 新内容会让刚改过的文件一直命中旧副本。只有「未命中」才走这一步，命中
    // 路径仍然零 stat。
    let fresh = fs::metadata(path).ok();
    let fresh_len = fresh.as_ref().map(|m| m.len()).unwrap_or(fresh_len);
    let fresh_mtime = fresh
        .as_ref()
        .and_then(|m| m.modified().ok())
        .or(fresh_mtime);
    store_body(path, fresh_len, fresh_mtime, body.clone());
    Some(body)
}
