//! 语音模型目录、完整性检查与就绪状态。

use serde::{Deserialize, Serialize};

mod files;
mod status;

pub(in crate::speech) use files::files_for;
pub use files::{qwenctc_files, sensevoice_files};
pub(in crate::speech) use status::find_wb_asr;
pub use status::{speech_model_dir, speech_status, speech_status_all};

/// One file a model needs on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechFileSpec {
    pub name: String,
    /// Path inside the engine directory, e.g. `sensevoice-onnx/tokens.txt`.
    pub rel_path: String,
    pub url: String,
    pub mirror_url: String,
    /// Lower bound on a plausible download; catches HTML error pages.
    pub min_bytes: u64,
    /// Exact size when we know it; a mismatch means a partial or stale file.
    pub exact_bytes: Option<u64>,
    /// Lowercase SHA-256 when we know it.
    pub sha256: Option<String>,
}

impl SpeechFileSpec {
    /// Build a spec in one go; keeps the catalog below readable.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::speech) fn new(
        name: &str,
        rel_path: &str,
        url: &str,
        mirror_url: &str,
        min_bytes: u64,
        exact_bytes: u64,
        sha256: Option<&str>,
    ) -> Self {
        Self {
            name: name.into(),
            rel_path: rel_path.into(),
            url: url.into(),
            mirror_url: mirror_url.into(),
            min_bytes,
            exact_bytes: Some(exact_bytes),
            sha256: sha256.map(|s| s.to_ascii_lowercase()),
        }
    }
}

/// What a single expected file looks like right now.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechFileStatus {
    pub name: String,
    pub path: String,
    pub present: bool,
    pub bytes: u64,
    pub expected_bytes: Option<u64>,
    /// `ok` / `missing` / `size` / `hash` / `error`
    pub state: String,
    pub detail: Option<String>,
}

impl SpeechFileStatus {
    pub fn ok(&self) -> bool {
        self.state == "ok"
    }
}

/// Result of checking one engine directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechStatus {
    pub engine: String,
    /// Files are verified *and* a runtime is available to run them.
    pub ready: bool,
    pub model_dir: String,
    /// Names of files that are missing or failed verification.
    pub missing: Vec<String>,
    pub files: Vec<SpeechFileStatus>,
    /// Verified bytes on disk across the expected files.
    pub present_bytes: u64,
    /// Total bytes once everything is downloaded.
    pub total_bytes: u64,
    /// Files check out but no runtime was found to execute them.
    #[serde(default)]
    pub runtime_missing: bool,
    pub message: Option<String>,
}

impl SpeechStatus {
    /// Fraction of the expected bytes already on disk, 0..=1.
    pub fn progress(&self) -> f32 {
        if self.total_bytes == 0 {
            return if self.ready { 1.0 } else { 0.0 };
        }
        (self.present_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
    }
}

/// Metadata for an engine shown in settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechEngineInfo {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub languages: String,
    pub total_bytes: u64,
}

pub const ENGINE_SENSEVOICE: &str = "sensevoice";
pub const ENGINE_QWENCTC: &str = "qwenctc";

/// Engines this build can actually run.
pub fn speech_engines() -> Vec<SpeechEngineInfo> {
    vec![
        SpeechEngineInfo {
            id: ENGINE_SENSEVOICE.into(),
            label: "SenseVoiceSmall (INT8)".into(),
            detail: "轻量本地识别，启动快；模型经 wb-asr 子进程推理。".into(),
            languages: "中文 / 英文 / 粤语 / 日语 / 韩语".into(),
            total_bytes: sum_bytes(&sensevoice_files()),
        },
        SpeechEngineInfo {
            id: ENGINE_QWENCTC.into(),
            label: "QwenCTC (Qwen3-ASR)".into(),
            detail: "Qwen3-ASR 编码器 + CTC 头，内置 ONNX 推理，识别更准、占用更大。".into(),
            languages: "多语种 + 中英混说".into(),
            total_bytes: sum_bytes(&qwenctc_files()),
        },
    ]
}

pub fn speech_engine_label(engine: &str) -> String {
    speech_engines()
        .into_iter()
        .find(|info| engine_eq(&info.id, engine))
        .map(|info| info.label)
        .unwrap_or_else(|| engine.to_string())
}

/// Normalize a stored engine id; unknown values fall back to SenseVoice.
pub fn normalize_engine(engine: &str) -> String {
    if engine_eq(engine, ENGINE_QWENCTC) {
        ENGINE_QWENCTC.into()
    } else {
        ENGINE_SENSEVOICE.into()
    }
}

pub(super) fn engine_eq(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

pub(in crate::speech) fn sum_bytes(files: &[SpeechFileSpec]) -> u64 {
    files
        .iter()
        .map(|f| f.exact_bytes.unwrap_or(f.min_bytes))
        .sum()
}
