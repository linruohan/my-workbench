//! Resident `wb-asr` process.
//!
//! Loading SenseVoice dominates dictation latency, so the recognizer stays up
//! for the whole time voice input is enabled. A one-shot process remains the
//! fallback when this `wb-asr` build has no `--serve` mode.

use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub(super) const READY_TIMEOUT: Duration = Duration::from_secs(60);
pub(super) const RESULT_TIMEOUT: Duration = Duration::from_secs(90);

static SERVE_UNSUPPORTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct WorkerKey {
    pub(super) bin: PathBuf,
    pub(super) model: PathBuf,
    pub(super) tokens: PathBuf,
    pub(super) language: String,
}

impl WorkerKey {
    fn new(bin: &Path, model_dir: &str, language: &str) -> Result<Self> {
        let root = Path::new(model_dir);
        let model = root.join("sensevoice-onnx/model.int8.onnx");
        let tokens = root.join("sensevoice-onnx/tokens.txt");
        if !model.is_file() || !tokens.is_file() {
            anyhow::bail!("SenseVoice 模型文件不完整");
        }
        let language = language.trim();
        let language = if language.is_empty() {
            "auto"
        } else {
            language
        };
        Ok(Self {
            bin: bin.to_path_buf(),
            model,
            tokens,
            language: language.to_string(),
        })
    }
}

pub(super) struct Worker {
    pub(super) key: WorkerKey,
    pub(super) child: Child,
    pub(super) stdin: ChildStdin,
    pub(super) lines: Receiver<String>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
pub(super) enum AskFail {
    /// The process answered; do not start a second recognizer for this clip.
    Recognize(anyhow::Error),
    /// The resident process did not answer. The caller may fall back.
    Process(anyhow::Error),
}

pub(super) struct AsrReply {
    pub text: Result<String>,
    /// `true` when a one-shot `wb-asr` (or another backend) should try.
    pub fallback: bool,
}

fn slot() -> &'static Mutex<Option<Worker>> {
    static SLOT: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub(super) fn serve_unsupported() -> bool {
    SERVE_UNSUPPORTED.load(Ordering::SeqCst)
}

pub(super) fn mark_unsupported() {
    SERVE_UNSUPPORTED.store(true, Ordering::SeqCst);
}

/// Drop the resident process so a model swap can delete its files.
pub(super) fn shutdown() {
    if let Ok(mut guard) = slot().lock() {
        *guard = None;
    }
}

/// Load the model now, so the first release does not pay for process startup.
pub(super) fn warm(bin: &Path, model_dir: &str, language: &str) -> Result<()> {
    if serve_unsupported() {
        anyhow::bail!("wb-asr 不支持常驻模式，请重新构建 {}", bin.display());
    }
    let key = WorkerKey::new(bin, model_dir, language)?;
    let mut guard = slot().lock().map_err(|_| anyhow!("语音引擎锁损坏"))?;
    ensure_worker(&mut guard, &key)
}

pub(super) fn transcribe(bin: &Path, model_dir: &str, wav_path: &str, language: &str) -> AsrReply {
    if serve_unsupported() {
        return process_reply(anyhow!(
            "wb-asr 不支持常驻模式，请重新构建 {}",
            bin.display()
        ));
    }
    let key = match WorkerKey::new(bin, model_dir, language) {
        Ok(key) => key,
        Err(err) => {
            return AsrReply {
                text: Err(err),
                fallback: false,
            };
        }
    };
    let Ok(mut guard) = slot().lock() else {
        return process_reply(anyhow!("语音引擎锁损坏"));
    };
    match dispatch(&mut guard, &key, wav_path) {
        Ok(text) => AsrReply {
            text: Ok(text),
            fallback: false,
        },
        Err(AskFail::Recognize(err)) => AsrReply {
            text: Err(err),
            fallback: false,
        },
        Err(AskFail::Process(err)) => {
            *guard = None;
            if serve_unsupported() {
                return AsrReply {
                    text: Err(err),
                    fallback: true,
                };
            }
            match dispatch(&mut guard, &key, wav_path) {
                Ok(text) => AsrReply {
                    text: Ok(text),
                    fallback: false,
                },
                Err(AskFail::Recognize(err)) => AsrReply {
                    text: Err(err),
                    fallback: false,
                },
                Err(AskFail::Process(err)) => AsrReply {
                    text: Err(err),
                    fallback: true,
                },
            }
        }
    }
}

fn process_reply(err: anyhow::Error) -> AsrReply {
    AsrReply {
        text: Err(err),
        fallback: true,
    }
}

fn dispatch(slot: &mut Option<Worker>, key: &WorkerKey, wav: &str) -> Result<String, AskFail> {
    ensure_worker(slot, key).map_err(AskFail::Process)?;
    let worker = slot.as_mut().expect("worker was just ensured");
    ask(worker, wav)
}

fn ensure_worker(slot: &mut Option<Worker>, key: &WorkerKey) -> Result<()> {
    if let Some(worker) = slot.as_mut()
        && worker.key == *key
        && matches!(worker.child.try_wait(), Ok(None))
    {
        return Ok(());
    }
    *slot = None;
    *slot = Some(spawn_worker(key)?);
    Ok(())
}

mod protocol;
mod spawn;

use protocol::ask;
use spawn::spawn_worker;
