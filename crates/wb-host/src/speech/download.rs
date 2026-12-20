//! 语音模型下载、校验与删除。

use super::*;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

/// Create the engine directory without downloading.
pub fn speech_ensure_models(engine: &str) -> Result<SpeechStatus> {
    speech_ensure_models_ex(engine, false)
}

/// Create the engine directory and, when `download` is set, fetch anything
/// missing. Files that fail verification are removed and fetched again.
pub fn speech_ensure_models_ex(engine: &str, download: bool) -> Result<SpeechStatus> {
    speech_ensure_models_with(engine, download, |_| {})
}

/// Same as [`speech_ensure_models_ex`], reporting `(file, done, total)` as it
/// streams each file so a UI can show real progress.
pub fn speech_ensure_models_with(
    engine: &str,
    download: bool,
    mut on_progress: impl FnMut(DownloadProgress),
) -> Result<SpeechStatus> {
    let engine = normalize_engine(engine);
    let dir = speech_model_dir(&engine)?;
    fs::create_dir_all(&dir).context("创建模型目录失败")?;
    if !download {
        return speech_status(&engine);
    }

    let proxy = wb_store::load_prefs()
        .ok()
        .and_then(|p| p.http_proxy)
        .filter(|p| !p.trim().is_empty());
    let mut builder = reqwest::blocking::Client::builder()
        // No total deadline: a 240 MB model on a slow link legitimately takes
        // many minutes, and aborting it would waste the whole download. Stalls
        // are surfaced by the read loop instead; `connect_timeout` still bounds
        // how long an unreachable host can hang.
        .connect_timeout(std::time::Duration::from_secs(30));
    if let Some(proxy) = proxy.as_deref() {
        if let Ok(proxy) = reqwest::Proxy::all(proxy) {
            builder = builder.proxy(proxy);
        }
    }
    let client = builder.build()?;

    // Small files first so the status turns green sooner.
    let mut specs = files_for(&engine);
    specs.sort_by_key(|f| f.exact_bytes.unwrap_or(f.min_bytes));

    let mut errors = Vec::new();
    for spec in specs {
        let path = dir.join(&spec.rel_path);
        if check_file(&dir, &spec).ok() {
            continue;
        }
        if path.exists() {
            // A wrong or partial file must go: resuming cannot fix it.
            let _ = fs::remove_file(&path);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Cached digests for this file are stale now that it is gone.
        invalidate_hash_cache(&engine)?;
        let expected = spec.exact_bytes.unwrap_or(spec.min_bytes);
        let mut reported = 0u64;
        on_progress(DownloadProgress {
            file: spec.name.clone(),
            done: 0,
            total: expected,
        });
        let result = download_file(&client, &spec.mirror_url, &path, |done, _| {
            report_progress(&mut on_progress, &spec.name, done, expected, &mut reported);
        })
        .or_else(|e| {
            log::warn!("镜像下载失败 {}：{e}", spec.name);
            // Restart the bar from zero so the fallback does not look stalled.
            reported = 0;
            on_progress(DownloadProgress {
                file: spec.name.clone(),
                done: 0,
                total: expected,
            });
            download_file(&client, &spec.url, &path, |done, _| {
                report_progress(&mut on_progress, &spec.name, done, expected, &mut reported);
            })
        })
        .and_then(|_| {
            let checked = check_file(&dir, &spec);
            if checked.ok() {
                Ok(())
            } else {
                Err(anyhow::anyhow!(
                    "{} 校验失败：{}",
                    spec.name,
                    checked.detail.unwrap_or(checked.state)
                ))
            }
        });
        if let Err(e) = result {
            let _ = fs::remove_file(&path);
            invalidate_hash_cache(&engine)?;
            errors.push(format!("{}：{e}", spec.name));
        }
    }

    let status = speech_status(&engine)?;
    if !errors.is_empty() {
        log::warn!("语音模型下载未全部完成：{}", errors.join("；"));
    }
    // The files on disk changed; drop any engine loaded from the old ones.
    if engine == ENGINE_QWENCTC {
        super::qwenctc::unload();
    }
    Ok(status)
}

/// One progress tick while downloading.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub file: String,
    pub done: u64,
    pub total: u64,
}

impl DownloadProgress {
    /// Whole-percent completion of the file being streamed, 0..=100.
    pub fn percent(&self) -> u32 {
        if self.total == 0 {
            return 0;
        }
        ((self.done as f64 / self.total as f64) * 100.0).clamp(0.0, 100.0) as u32
    }
}

fn download_file(
    client: &reqwest::blocking::Client,
    url: &str,
    path: &Path,
    mut on_bytes: impl FnMut(u64, u64),
) -> Result<()> {
    let mut resp = client.get(url).send().context("下载语音模型失败")?;
    if !resp.status().is_success() {
        bail!("下载失败 HTTP {}", resp.status());
    }
    // `Content-Length` is the body length; use it when the server reports one.
    let total = resp.content_length().unwrap_or(0);
    let tmp = path.with_extension("part");
    {
        let mut file = fs::File::create(&tmp)?;
        let mut copied = 0u64;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let read = match resp.read(&mut buf) {
                Ok(read) => read,
                Err(e) => {
                    let _ = fs::remove_file(&tmp);
                    // The client has no per-read timeout of its own, so a
                    // stalled transfer surfaces here as an I/O error.
                    return Err(e).with_context(|| {
                        format!("下载中断（已收到 {} 字节）", human_bytes(copied))
                    });
                }
            };
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read])?;
            copied += read as u64;
            on_bytes(copied, total);
        }
        if copied == 0 {
            let _ = fs::remove_file(&tmp);
            bail!("下载内容为空（可能是错误页）");
        }
        file.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn human_bytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// Emit a progress tick, throttled so a large file does not flood the UI.
pub(in crate::speech) fn report_progress(
    on_progress: &mut impl FnMut(DownloadProgress),
    file: &str,
    done: u64,
    expected: u64,
    reported: &mut u64,
) {
    if done.saturating_sub(*reported) >= 2 * 1024 * 1024 || done == expected {
        *reported = done;
        on_progress(DownloadProgress {
            file: file.to_string(),
            done,
            total: expected,
        });
    }
}

/// Remove every file of an engine so it can be downloaded again.
pub fn speech_remove_models(engine: &str) -> Result<SpeechStatus> {
    let engine = normalize_engine(engine);
    // The resident recognizer keeps the model file open.
    speech_asr_release();
    if engine == ENGINE_QWENCTC {
        super::qwenctc::unload();
    }
    let dir = speech_model_dir(&engine)?;
    for spec in files_for(&engine) {
        let path = dir.join(&spec.rel_path);
        if path.exists() {
            fs::remove_file(&path).with_context(|| format!("删除 {} 失败", path.display()))?;
        }
    }
    speech_status(&engine)
}
