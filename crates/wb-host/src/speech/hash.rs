//! 语音模型文件哈希与缓存。

use super::*;
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use wb_store::ensure_data_dir;

pub(super) fn sha256_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        if read < buf.len() {
            break;
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Verification results keyed by path, so reopening settings does not re-read
/// hundreds of megabytes. A changed size or mtime invalidates the entry.
pub(super) type HashCache = std::collections::HashMap<PathBuf, CacheEntry>;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::speech) struct CacheEntry {
    pub(in crate::speech) len: u64,
    /// Modification time in milliseconds since the Unix epoch.
    pub(in crate::speech) mtime_ms: Option<u64>,
    pub(in crate::speech) sha256: String,
}

pub(super) fn hash_cache() -> &'static Mutex<HashCache> {
    static CACHE: OnceLock<Mutex<HashCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashCache::new()))
}

/// Where digests are persisted between runs.
pub(super) fn hash_cache_path() -> Option<PathBuf> {
    ensure_data_dir()
        .ok()
        .map(|dir| dir.join("models").join(".verify.json"))
}

/// Load the on-disk cache once per process. Hashing half a gigabyte takes
/// seconds, so the result must survive a restart.
pub(super) fn ensure_cache_loaded() {
    static LOADED: OnceLock<()> = OnceLock::new();
    LOADED.get_or_init(|| {
        let Some(path) = hash_cache_path() else {
            return;
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return;
        };
        let Ok(entries) = serde_json::from_str::<HashCache>(&raw) else {
            log::debug!("校验缓存无法解析，将重新计算：{}", path.display());
            return;
        };
        if let Ok(mut cache) = hash_cache().lock() {
            cache.extend(entries);
        }
    });
}

/// Write the cache back. Only called when an entry actually changed.
pub(super) fn persist_cache(cache: &HashCache) {
    let Some(path) = hash_cache_path() else {
        return;
    };
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return;
    }
    match serde_json::to_string(cache) {
        Ok(raw) => {
            let tmp = path.with_extension("json.part");
            if fs::write(&tmp, raw).is_err() || fs::rename(&tmp, &path).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
        Err(e) => log::debug!("校验缓存序列化失败：{e}"),
    }
}

/// Files touched this recently are re-hashed instead of trusted from cache.
/// Timestamps have coarse resolution, so two writes within the same tick can
/// look identical; caching those would return a stale digest.
const CACHE_SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

pub(super) fn mtime_ms(modified: Option<std::time::SystemTime>) -> Option<u64> {
    modified?
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

/// SHA-256 of `path`, reusing a cached digest while size and mtime match.
pub(in crate::speech) fn cached_sha256(
    path: &Path,
    len: u64,
    modified: Option<std::time::SystemTime>,
) -> Result<String> {
    ensure_cache_loaded();
    let settled = modified.is_some_and(|time| {
        std::time::SystemTime::now()
            .duration_since(time)
            .is_ok_and(|age| age > CACHE_SETTLE)
    });
    let stamp = mtime_ms(modified);

    if settled
        && let Ok(cache) = hash_cache().lock()
        && let Some(entry) = cache.get(path)
        && entry.len == len
        && entry.mtime_ms == stamp
    {
        return Ok(entry.sha256.clone());
    }
    let digest = sha256_file(path)?;
    // A file written moments ago may still change without a new timestamp,
    // so it is never cached; that also keeps the test suite deterministic.
    if settled {
        let mut written = None;
        if let Ok(mut cache) = hash_cache().lock() {
            cache.insert(
                path.to_path_buf(),
                CacheEntry {
                    len,
                    mtime_ms: stamp,
                    sha256: digest.clone(),
                },
            );
            written = Some(cache.clone());
        }
        if let Some(cache) = written {
            persist_cache(&cache);
        }
    } else if let Ok(mut cache) = hash_cache().lock() {
        cache.remove(path);
    }
    Ok(digest)
}

/// Forget cached digests for one engine (after download or delete).
pub(in crate::speech) fn invalidate_hash_cache(engine: &str) -> Result<()> {
    let dir = speech_model_dir(engine)?;
    if let Ok(mut cache) = hash_cache().lock() {
        cache.retain(|path, _| !path.starts_with(&dir));
    }
    Ok(())
}

pub(in crate::speech) fn check_file(dir: &Path, spec: &SpeechFileSpec) -> SpeechFileStatus {
    let path = dir.join(&spec.rel_path);
    let mut status = SpeechFileStatus {
        name: spec.name.clone(),
        path: path.to_string_lossy().to_string(),
        present: false,
        bytes: 0,
        expected_bytes: spec.exact_bytes,
        state: "missing".into(),
        detail: None,
    };
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(_) => {
            status.detail = Some("尚未下载".into());
            return status;
        }
    };
    status.present = true;
    status.bytes = meta.len();
    if let Some(exact) = spec.exact_bytes {
        if meta.len() != exact {
            status.state = "size".into();
            status.detail = Some(format!(
                "大小不符（{} / {} 字节），可能未下载完",
                meta.len(),
                exact
            ));
            return status;
        }
    } else if meta.len() < spec.min_bytes {
        status.state = "size".into();
        status.detail = Some(format!("文件过小（{} 字节）", meta.len()));
        return status;
    }
    if let Some(expect) = spec.sha256.as_deref().filter(|s| !s.is_empty()) {
        let modified = meta.modified().ok();
        match cached_sha256(&path, meta.len(), modified) {
            Ok(actual) if actual.eq_ignore_ascii_case(expect) => {}
            Ok(actual) if actual.eq_ignore_ascii_case(expect) => {}
            Ok(actual) => {
                status.state = "hash".into();
                status.detail = Some(format!(
                    "内容校验失败（{}… 应为 {}…）",
                    &actual[..actual.len().min(12)],
                    &expect[..expect.len().min(12)]
                ));
                return status;
            }
            Err(e) => {
                status.state = "error".into();
                status.detail = Some(format!("读取失败：{e}"));
                return status;
            }
        }
    }
    status.state = "ok".into();
    status
}
