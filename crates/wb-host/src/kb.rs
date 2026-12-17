use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use walkdir::WalkDir;
use wb_domain::{is_kb_extension, is_text_extension};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub relative: String,
    /// 列目录时顺手拿到的 `(len, mtime)`，搜索缓存用它当键，热路径就少掉每文件
    /// 一次 `metadata()`（本机 2000 个文件约 90ms，杀毒软件还会放大）。界面用不到，
    /// 不进序列化，旧调用方仍是默认值。
    #[serde(skip)]
    pub len: u64,
    #[serde(skip)]
    pub mtime: Option<SystemTime>,
}

/// A file's `(len, mtime)` captured while listing the vault.
pub type KbFileStamp = (u64, Option<SystemTime>);

/// One content / path hit from a lightweight vault scan (no SQLite FTS).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbSearchHit {
    pub path: String,
    pub relative: String,
    pub line: usize,
    pub snippet: String,
}

pub fn pick_file() -> Option<PathBuf> {
    rfd::FileDialog::new().pick_file()
}

pub fn read_text(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("读取失败: {}", path.display()))
}

/// 原子写入：先写同目录临时文件再 rename。之前直接 `fs::write`，
/// 写到一半崩溃/断电会留下半篇内容，把整篇笔记弄坏。
pub fn write_text(path: &Path, contents: &str) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "note".into());
    let tmp = parent.join(format!(".{name}.wb-tmp"));
    fs::write(&tmp, contents).with_context(|| format!("写入临时文件失败: {}", tmp.display()))?;
    if fs::rename(&tmp, path).is_ok() {
        // 搜索缓存里还是旧内容：立刻作废，免得刚保存的笔记搜不到。
        invalidate_cached_body(path);
        return Ok(());
    }
    // Windows 上目标被外部程序独占时 rename 会失败，回退到直接覆盖。
    let result = fs::write(path, contents).with_context(|| format!("写入失败: {}", path.display()));
    let _ = fs::remove_file(&tmp);
    invalidate_cached_body(path);
    result
}

pub fn exists(path: &Path) -> bool {
    path.exists()
}

pub fn remove_path(path: &Path) -> Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)?;
    } else if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn git_branch(root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange {
    pub status: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSnapshot {
    pub branch: String,
    pub changes: Vec<GitChange>,
}

/// Parse `git status --porcelain -b` output.
pub fn parse_git_status(text: &str) -> GitSnapshot {
    let mut branch = String::new();
    let mut changes = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            branch = rest.trim().to_string();
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let status = line[..2].trim().to_string();
        let path = line[3..].trim().to_string();
        if path.is_empty() {
            continue;
        }
        changes.push(GitChange { status, path });
    }
    GitSnapshot { branch, changes }
}

fn git_output(cwd: &Path, args: &[&str]) -> Result<std::process::Output> {
    Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .with_context(|| format!("无法运行 git {}", args.join(" ")))
}

fn git_ok(cwd: &Path, args: &[&str]) -> Result<String> {
    let out = git_output(cwd, args)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!(
            "{}",
            if err.is_empty() {
                format!("git {} 失败", args.join(" "))
            } else {
                err
            }
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn worktree_slug(raw: &str) -> String {
    let mut slug: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    slug.truncate(40);
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "session".into()
    } else {
        slug
    }
}

/// Create or reuse a git worktree under `<repo>/.wb-worktrees/<slug>`.
/// The directory is listed in `.git/info/exclude` so the main tree stays clean.
/// This does not merge or rebase.
pub fn ensure_session_worktree(workspace: &Path, raw_slug: &str) -> Result<PathBuf> {
    let top = git_ok(workspace, &["rev-parse", "--show-toplevel"])
        .map_err(|_| anyhow::anyhow!("当前工作区不是 git 仓库，不能开 worktree"))?;
    let top = PathBuf::from(top);
    let slug = worktree_slug(raw_slug);
    let exclude = top.join(".git").join("info").join("exclude");
    if let Ok(mut text) = fs::read_to_string(&exclude) {
        if !text.contains(".wb-worktrees/") {
            if !text.ends_with('\n') && !text.is_empty() {
                text.push('\n');
            }
            text.push_str(".wb-worktrees/\n");
            let _ = fs::write(&exclude, text);
        }
    }
    let dest = top.join(".wb-worktrees").join(&slug);
    if dest.join(".git").exists() {
        return Ok(dest);
    }
    fs::create_dir_all(top.join(".wb-worktrees"))?;
    let branch = format!("wb/{slug}");
    let dest_arg = dest.display().to_string();
    if git_ok(&top, &["worktree", "add", "-b", &branch, &dest_arg, "HEAD"]).is_err() {
        git_ok(&top, &["worktree", "add", &dest_arg, &branch])?;
    }
    Ok(dest)
}

/// Merge the session worktree's branch into the main checkout's current branch.
/// Refuses unless `worktree` is under `.wb-worktrees`, and refuses when the main
/// checkout has uncommitted changes. Does not delete the worktree.
pub fn merge_session_worktree(worktree: &Path) -> Result<String> {
    let under = worktree
        .components()
        .any(|part| part.as_os_str() == ".wb-worktrees");
    if !under {
        bail!("只能合并 .wb-worktrees 里的会话目录");
    }
    let branch = git_ok(worktree, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch == "HEAD" {
        bail!("会话目录处于分离头指针，不能合并");
    }
    let common = git_ok(
        worktree,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let main = Path::new(&common)
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| anyhow::anyhow!("找不到主工作区"))?;
    if !git_ok(&main, &["status", "--porcelain"])?.is_empty() {
        bail!("主工作区有未提交改动，先处理后再合并");
    }
    let target = git_ok(&main, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if target == branch {
        bail!("主工作区已经在 {branch}");
    }
    let message = git_ok(&main, &["merge", "--ff-only", &branch])?;
    Ok(format!(
        "已将 {branch} 快进合并到 {target}{}",
        if message.is_empty() {
            String::new()
        } else {
            format!("\n{message}")
        }
    ))
}

pub fn git_branches(root: &Path) -> Result<Vec<String>> {
    let text = git_ok(root, &["branch", "--format=%(refname:short)"])?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

pub fn git_remote_branches(root: &Path) -> Result<Vec<String>> {
    let text = git_ok(root, &["branch", "-r", "--format=%(refname:short)"])?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.ends_with("/HEAD"))
        .map(str::to_string)
        .collect())
}

pub fn git_snapshot(root: &Path) -> Option<GitSnapshot> {
    let out = Command::new("git")
        .args(["status", "--porcelain", "-b"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(parse_git_status(&String::from_utf8_lossy(&out.stdout)))
}

fn skip_walk_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "node_modules" | "target" | "dist" | "build" | "vendor" | ".git"
        )
}

/// 列目录，并告诉调用方是否碰到上限（碰到＝库里还有文件没列出来）。
pub fn list_files_recursive_capped(root: &Path, max: usize) -> Result<(Vec<KbEntry>, bool)> {
    let mut out = Vec::new();
    let mut truncated = false;
    let walker = WalkDir::new(root).into_iter().filter_entry(|entry| {
        entry.depth() == 0 || !skip_walk_dir(&entry.file_name().to_string_lossy())
    });
    for entry in walker.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path == root {
            continue;
        }
        let meta = entry.metadata()?;
        if meta.is_dir() {
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !is_kb_extension(ext) {
            continue;
        }
        // 只有真的还有一篇可打开的文件没列时才标记截断，
        // 目录 / 非 md 文件堆在上限后面不算。
        if out.len() >= max {
            truncated = true;
            break;
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let relative = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| name.clone());
        out.push(KbEntry {
            path: path.to_string_lossy().to_string(),
            name,
            is_dir: false,
            relative,
            len: meta.len(),
            mtime: meta.modified().ok(),
        });
    }
    Ok((out, truncated))
}

pub fn list_files_recursive(root: &Path, max: usize) -> Result<Vec<KbEntry>> {
    list_files_recursive_capped(root, max).map(|(entries, _)| entries)
}

pub fn create_markdown(dir: &Path, name: &str) -> Result<PathBuf> {
    let file = if name.ends_with(".md") {
        dir.join(name)
    } else {
        dir.join(format!("{name}.md"))
    };
    if file.exists() {
        bail!("文件已存在: {}", file.display());
    }
    write_text(&file, "# \n")?;
    Ok(file)
}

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
const CACHE_REVALIDATE_AFTER: Duration = Duration::from_secs(2);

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
fn cached_text(path: &Path, len: u64, mtime: Option<SystemTime>) -> Option<Arc<str>> {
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
    let Some(text) = cached_text(path, len, mtime) else {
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

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn capped_listing_reports_truncation_only_when_a_file_is_left_out() {
        let dir = std::env::temp_dir().join(format!("wb-kb-cap-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        for name in ["a.md", "b.md", "c.md"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        // 目录 / 非 md 文件不算在截断里：上限 3 刚好列完 3 篇。
        fs::write(dir.join("ignored.bin"), "x").unwrap();
        let (all, truncated) = list_files_recursive_capped(&dir, 3).unwrap();
        assert_eq!(all.len(), 3);
        assert!(!truncated, "只有目录和非 md 文件剩下，不算截断");

        let (two, truncated) = list_files_recursive_capped(&dir, 2).unwrap();
        assert_eq!(two.len(), 2);
        assert!(truncated, "还剩一篇 md 没列出来");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_body_and_skips_when_empty_query() {
        let dir = std::env::temp_dir().join(format!("wb-kb-search-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.md"), "# Hello\nfindme unique-token\n").unwrap();
        fs::write(dir.join("b.md"), "nothing here\n").unwrap();
        assert!(search_kb_content(&dir, "  ", 50, 10).unwrap().is_empty());
        let hits = search_kb_content(&dir, "unique-token", 50, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].relative, "a.md");
        assert_eq!(hits[0].line, 2);
        fs::write(dir.join("unique-token.md"), "no match in body\n").unwrap();
        let named = search_kb_content(&dir, "unique-token", 50, 10).unwrap();
        assert!(
            named
                .iter()
                .any(|h| h.relative == "unique-token.md" && h.line == 0)
        );
        assert!(named.iter().any(|h| h.relative == "a.md" && h.line == 2));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ascii_query_matches_inside_cjk_lines() {
        // 中文正文里夹着英文：ASCII 查询按字节比较，不能因为「整行不是 ASCII」
        // 就退回逐行小写化；片段仍然要取原文那行。
        let dir = std::env::temp_dir().join(format!("wb-kb-mixed-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("会议.md"),
            "# 会议
第二行 写的是 Weekly Review 结论
第三行无关
",
        )
        .unwrap();
        let hits = search_kb_content(&dir, "weekly", 50, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
        assert!(hits[0].snippet.contains("Weekly Review"));
        // 查询全大写同样命中。
        assert_eq!(search_kb_content(&dir, "WEEKLY", 50, 10).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cjk_query_returns_the_original_line_as_snippet() {
        let dir = std::env::temp_dir().join(format!("wb-kb-cjk-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("a.md"),
            "# 标题
这里写着 ABC 与纪要
",
        )
        .unwrap();
        let hits = search_kb_content(&dir, "纪要", 50, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
        // 非 ASCII 查询走「整篇折小写」，片段必须来自原文，不能显示折过的副本。
        assert!(hits[0].snippet.contains("ABC"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cached_bodies_follow_saves_and_external_edits() {
        let dir = std::env::temp_dir().join(format!("wb-kb-cache-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let note = dir.join("note.md");
        write_text(&note, "第一版 alpha\n").unwrap();
        assert_eq!(search_kb_content(&dir, "alpha", 50, 10).unwrap().len(), 1);

        // 走 write_text 的保存要立刻让缓存失效，否则刚写的内容搜不到。
        write_text(&note, "第二版 beta\n").unwrap();
        assert!(search_kb_content(&dir, "alpha", 50, 10).unwrap().is_empty());
        assert_eq!(search_kb_content(&dir, "beta", 50, 10).unwrap().len(), 1);

        // 外部编辑器改文件（没经过 write_text）：尺寸变了就要重读。
        fs::write(&note, "第三版 gamma，变长了\n").unwrap();
        assert_eq!(search_kb_content(&dir, "gamma", 50, 10).unwrap().len(), 1);
        assert_eq!(search_kb_content(&dir, "gamma", 50, 10).unwrap()[0].line, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn listing_stamps_feed_the_indexed_search() {
        let dir = std::env::temp_dir().join(format!("wb-kb-stamp-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.md"), "alpha needle\n").unwrap();
        fs::write(dir.join("b.md"), "beta\n").unwrap();

        // 列目录时就带上 (len, mtime)，搜索才能免掉每文件一次 stat。
        let entries = list_files_recursive(&dir, 50).unwrap();
        assert_eq!(entries.len(), 2);
        for entry in &entries {
            let actual = fs::metadata(&entry.path).unwrap();
            assert_eq!(entry.len, actual.len(), "{}", entry.path);
            assert_eq!(entry.mtime, actual.modified().ok(), "{}", entry.path);
        }

        let pairs: Vec<(String, String)> = entries
            .iter()
            .map(|e| (e.path.clone(), e.relative.clone()))
            .collect();
        let stamps: HashMap<String, KbFileStamp> = entries
            .iter()
            .map(|e| (e.path.clone(), (e.len, e.mtime)))
            .collect();
        let indexed = search_kb_indexed_cancellable(&pairs, &stamps, "needle", 10, || false);
        let plain = search_kb_entries_cancellable(&pairs, "needle", 10, || false);
        assert_eq!(indexed.len(), 1);
        assert_eq!(indexed[0].relative, plain[0].relative);

        // 外部改了文件后重新列目录：新戳（长度变了）让缓存失效，零 stat 也不读旧内容。
        let note = dir.join("a.md");
        fs::write(&note, "alpha replaced\n").unwrap();
        let relisted = list_files_recursive(&dir, 50).unwrap();
        let relisted_pairs: Vec<(String, String)> = relisted
            .iter()
            .map(|e| (e.path.clone(), e.relative.clone()))
            .collect();
        let relisted_stamps: HashMap<String, KbFileStamp> = relisted
            .iter()
            .map(|e| (e.path.clone(), (e.len, e.mtime)))
            .collect();
        assert_eq!(
            search_kb_indexed_cancellable(
                &relisted_pairs,
                &relisted_stamps,
                "replaced",
                10,
                || false
            )
            .len(),
            1
        );

        // 列表没刷新（旧戳）时，缓存只在 CACHE_REVALIDATE_AFTER 窗口内被信任；
        // 过了窗口要 stat 校验并重读，不能一直拿着旧副本。
        let stale = stamps.clone();
        std::thread::sleep(CACHE_REVALIDATE_AFTER + std::time::Duration::from_millis(100));
        let refreshed = search_kb_indexed_cancellable(&pairs, &stale, "replaced", 10, || false);
        assert_eq!(refreshed.len(), 1, "旧列表过了校验窗口要能重读到新内容");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_scan_keeps_file_order_and_hit_cap() {
        let dir = std::env::temp_dir().join(format!("wb-kb-par-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut entries: Vec<(String, String)> = Vec::new();
        for i in 0..150 {
            let name = format!("n{i:03}.md");
            let body = if i % 3 == 0 {
                format!("line one\nneedle {i}\n")
            } else {
                format!("nothing here {i}\n")
            };
            fs::write(dir.join(&name), body).unwrap();
            entries.push((dir.join(&name).to_string_lossy().to_string(), name));
        }
        let hits = search_kb_entries_cancellable(&entries, "needle", 100, || false);
        assert_eq!(hits.len(), 50);
        // 结果按文件列表顺序返回，和顺序扫描一致。
        let expected: Vec<String> = (0..150)
            .filter(|i| i % 3 == 0)
            .map(|i| format!("n{i:03}.md"))
            .collect();
        let got: Vec<String> = hits.iter().map(|hit| hit.relative.clone()).collect();
        assert_eq!(got, expected);
        // 命数上限依然生效。
        let capped = search_kb_entries_cancellable(&entries, "needle", 7, || false);
        assert_eq!(capped.len(), 7);
        assert_eq!(capped[0].line, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_branch_and_porcelain_lines() {
        let snap = parse_git_status("## main...origin/main [ahead 1]\n M src/a.rs\n?? new.txt\n");
        assert_eq!(snap.branch, "main...origin/main [ahead 1]");
        assert_eq!(snap.changes.len(), 2);
        assert_eq!(snap.changes[0].status, "M");
        assert_eq!(snap.changes[0].path, "src/a.rs");
        assert_eq!(snap.changes[1].status, "??");
        assert_eq!(snap.changes[1].path, "new.txt");
    }

    #[test]
    fn session_worktree_reuses_the_same_directory() {
        let dir = std::env::temp_dir().join(format!(
            "wb-wt-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .args(args)
                .current_dir(&dir)
                .env("GIT_AUTHOR_NAME", "wb")
                .env("GIT_AUTHOR_EMAIL", "wb@example.com")
                .env("GIT_COMMITTER_NAME", "wb")
                .env("GIT_COMMITTER_EMAIL", "wb@example.com")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init"]);
        git(&["commit", "--allow-empty", "-m", "init"]);
        let first = ensure_session_worktree(&dir, "thread/1").unwrap();
        let second = ensure_session_worktree(&dir, "thread/1").unwrap();
        assert_eq!(first, second);
        assert!(first.join(".git").exists());
        fs::write(first.join("note.txt"), "from-session").unwrap();
        let status = Command::new("git")
            .args(["add", "note.txt"])
            .current_dir(&first)
            .status()
            .unwrap();
        assert!(status.success());
        let status = Command::new("git")
            .args(["commit", "-m", "note"])
            .current_dir(&first)
            .env("GIT_AUTHOR_NAME", "wb")
            .env("GIT_AUTHOR_EMAIL", "wb@example.com")
            .env("GIT_COMMITTER_NAME", "wb")
            .env("GIT_COMMITTER_EMAIL", "wb@example.com")
            .status()
            .unwrap();
        assert!(status.success());
        let merged = merge_session_worktree(&first).unwrap();
        assert!(merged.contains("合并"));
        assert_eq!(
            fs::read_to_string(dir.join("note.txt")).unwrap(),
            "from-session"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// 命令面板的正文搜索：原来每次按键都 `search_kb_content`（重扫目录 + 只扫前
    /// 400 篇），现在复用列目录结果走 `search_kb_indexed_cancellable`（2000 篇）。
    ///
    /// 跑法：`cargo test -p wb-host --lib -- --ignored --nocapture bench_palette_search`
    #[test]
    #[ignore]
    fn bench_palette_search_indexed_vs_scan_2000_files() {
        let dir = std::env::temp_dir().join(format!("wb-kb-palette-bench-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let filler = "笔记正文，包含一些常见的词与句子。".repeat(60);
        for i in 0..2000 {
            let body = format!(
                "# 笔记 {i}
{filler}
唯一标记 token-{i}
{filler}
",
                filler = filler
            );
            fs::write(dir.join(format!("note-{i}.md")), body).unwrap();
        }
        let listed = list_files_recursive(&dir, 100_000).unwrap();
        let entries: Vec<(String, String)> = listed
            .iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| (entry.path.clone(), entry.relative.clone()))
            .collect();
        let stamps: HashMap<String, KbFileStamp> = listed
            .iter()
            .map(|entry| (entry.path.clone(), (entry.len, entry.mtime)))
            .collect();

        // 原路径：每次按键重新扫盘，只扫前 400 篇。
        let started = std::time::Instant::now();
        let scan = search_kb_content(&dir, "token-1500", 400, 12).unwrap_or_default();
        let scan_cost = started.elapsed();

        // 新路径：复用列目录结果与正文缓存。
        let mut indexed_best = std::time::Duration::from_secs(60);
        let mut indexed = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            indexed = search_kb_indexed_cancellable(&entries, &stamps, "token-1500", 12, || false);
            indexed_best = indexed_best.min(started.elapsed());
        }
        println!(
            "bench host/palette {} files: scan400={:?} (hits {}) indexed={:?} (hits {})",
            entries.len(),
            scan_cost,
            scan.len(),
            indexed_best,
            indexed.len()
        );
        // 第 1500 号文件在前 400 篇之外：原路径搜不到，新路径能搜到。
        assert!(scan.is_empty());
        assert_eq!(indexed.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    /// §5 基线：知识库检索在「冷缓存 / 热缓存」下的耗时。
    /// 跑法：`cargo test -p wb-host --lib --release -- --ignored --nocapture bench_`
    #[test]
    #[ignore = "性能基线，用 --ignored 手动跑"]
    fn bench_search_2000_files() {
        let dir = std::env::temp_dir().join(format!("wb-kb-bench-{}", wb_domain::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 2000 篇 × 约 8KB ≈ 16MB，接近个人库的中位数。
        let filler = "笔记正文，包含一些常见的词与句子。".repeat(60);
        for i in 0..2000 {
            let body = format!(
                "# 笔记 {i}\n{filler}\n唯一标记 token-{i}\n{filler}\n",
                filler = filler
            );
            fs::write(dir.join(format!("note-{i}.md")), body).unwrap();
        }
        // 面板的真实路径：列目录一次拿 `(len, mtime)`，之后每次按键只按戳查缓存。
        let started = std::time::Instant::now();
        let listed = list_files_recursive(&dir, 100_000).unwrap();
        let list_cost = started.elapsed();
        let entries: Vec<(String, String)> = listed
            .iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| (entry.path.clone(), entry.relative.clone()))
            .collect();
        let stamps: HashMap<String, KbFileStamp> = listed
            .iter()
            .map(|entry| (entry.path.clone(), (entry.len, entry.mtime)))
            .collect();

        let started = std::time::Instant::now();
        let cold = search_kb_indexed_cancellable(&entries, &stamps, "token-1500", 80, || false);
        let cold_cost = started.elapsed();

        // 连跑几次取最小值：临时目录刚写完，杀毒软件会让前几次的 stat 明显偏慢，
        // 平均值会把「代码本身的成本」淹没掉。
        let mut warm_best = std::time::Duration::from_secs(60);
        let mut warm = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            warm = search_kb_indexed_cancellable(&entries, &stamps, "token-1500", 80, || false);
            warm_best = warm_best.min(started.elapsed());
        }
        let warm_cost = warm_best;

        // 命中面很宽的词：验证并行扫描在「最后一个文件才命中」时也要读完。
        let started = std::time::Instant::now();
        let wide = search_kb_indexed_cancellable(&entries, &stamps, "笔记正文", 80, || false);
        let wide_cost = started.elapsed();

        println!(
            "bench host/{} files: list={:?} cold={:?} (hits {}) warm={:?} (hits {}) wide={:?} (hits {})",
            entries.len(),
            list_cost,
            cold_cost,
            cold.len(),
            warm_cost,
            warm.len(),
            wide_cost,
            wide.len()
        );
        assert_eq!(cold.len(), 1);
        assert_eq!(wide.len(), 80);
        let _ = fs::remove_dir_all(&dir);
    }

    /// 决定「要不要上 FTS5」的规模扫描：单库 2000 / 5000 / 10000 篇同尺寸笔记，
    /// 看冷搜索（首次全量读盘）什么时候过 1 秒。文档里挂起 FTS5 的前提就是
    /// 「库大到扫描超过 1 秒」，这个基准把这个判断变成可复现的数字。
    ///
    /// 跑法：`cargo test -p wb-host --lib --release -- --ignored --nocapture bench_search_vault_scaling`
    #[test]
    #[ignore = "性能基线，用 --ignored 手动跑（会写几百 MB 临时文件）"]
    fn bench_search_vault_scaling() {
        let filler = "笔记正文，包含一些常见的词与句子。".repeat(60);
        for files in [2000usize, 5000, 10_000] {
            let dir =
                std::env::temp_dir().join(format!("wb-kb-scale-{}-{}", files, wb_domain::now_ms()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            for i in 0..files {
                let body = format!(
                    "# 笔记 {i}
{filler}
唯一标记 token-{i}
",
                    filler = filler
                );
                fs::write(dir.join(format!("note-{i}.md")), body).unwrap();
            }
            let listed = list_files_recursive(&dir, 100_000).unwrap();
            let pairs: Vec<(String, String)> = listed
                .iter()
                .map(|e| (e.path.clone(), e.relative.clone()))
                .collect();
            let stamps: HashMap<String, KbFileStamp> = listed
                .iter()
                .map(|e| (e.path.clone(), (e.len, e.mtime)))
                .collect();
            let target = format!("token-{}", files - 1);

            let started = std::time::Instant::now();
            let cold = search_kb_indexed_cancellable(&pairs, &stamps, &target, 80, || false);
            let cold_cost = started.elapsed();
            let mut warm_best = std::time::Duration::from_secs(60);
            for _ in 0..3 {
                let started = std::time::Instant::now();
                search_kb_indexed_cancellable(&pairs, &stamps, &target, 80, || false);
                warm_best = warm_best.min(started.elapsed());
            }
            let bytes: u64 = listed.iter().map(|e| e.len).sum();
            println!(
                "bench scale files={files} bytes={:.1}MB cold={cold_cost:?} warm={warm_best:?} hits={}",
                bytes as f64 / 1024.0 / 1024.0,
                cold.len()
            );
            assert_eq!(cold.len(), 1);
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
