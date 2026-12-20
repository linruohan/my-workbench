use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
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

mod git;
mod search;

pub use git::*;
#[cfg(test)]
pub(in crate::kb) use search::CACHE_REVALIDATE_AFTER;
pub use search::*;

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

#[cfg(test)]
mod bench;
#[cfg(test)]
mod search_tests;
