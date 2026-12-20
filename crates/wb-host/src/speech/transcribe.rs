//! 语音识别预热、转写与当前引擎选择。

use super::*;
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

/// Load the engine up front so the first dictation is not slowed by it.
///
/// SenseVoice stays in a resident `wb-asr` process. QwenCTC stays in-process.
pub fn speech_warm(engine: &str) -> Result<SpeechStatus> {
    let engine = normalize_engine(engine);
    let status = speech_status(&engine)?;
    if !status.ready {
        return Ok(status);
    }
    match engine.as_str() {
        ENGINE_QWENCTC => {
            speech_asr_release();
            super::qwenctc::warm(Path::new(&status.model_dir))?;
        }
        _ => {
            let bin = find_wb_asr().context("找不到 wb-asr，无法预热 SenseVoice")?;
            super::asr_proc::warm(&bin, &status.model_dir, &preferred_language())?;
        }
    }
    Ok(status)
}

/// Stop the resident SenseVoice process and release its model memory.
pub fn speech_asr_release() {
    super::asr_proc::shutdown();
}

fn preferred_language() -> String {
    wb_store::load_prefs()
        .ok()
        .and_then(|prefs| prefs.voice.language)
        .map(|lang| lang.trim().to_string())
        .filter(|lang| !lang.is_empty())
        .unwrap_or_else(|| "auto".into())
}

fn run_wb_asr(bin: &Path, model_dir: &str, wav_path: &str, language: &str) -> Result<String> {
    let super::asr_proc::AsrReply { text, fallback } =
        super::asr_proc::transcribe(bin, model_dir, wav_path, language);
    match text {
        Ok(text) if !text.trim().is_empty() => return Ok(text),
        Ok(_) => bail!("未识别到语音内容"),
        Err(err) if !fallback => return Err(err),
        Err(err) => log::warn!("常驻 wb-asr 不可用（{err:#}），改为单次启动"),
    }
    run_wb_asr_oneshot(bin, model_dir, wav_path, language)
}

fn run_wb_asr_oneshot(
    bin: &Path,
    model_dir: &str,
    wav_path: &str,
    language: &str,
) -> Result<String> {
    let tokens = Path::new(model_dir).join("sensevoice-onnx/tokens.txt");
    let model = Path::new(model_dir).join("sensevoice-onnx/model.int8.onnx");
    let mut cmd = Command::new(bin);
    cmd.arg("--tokens")
        .arg(&tokens)
        .arg("--model")
        .arg(&model)
        .arg("--language")
        .arg(language)
        .arg(wav_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().context("启动 wb-asr 失败")?;
    if out.status.success() {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !text.is_empty() {
            return Ok(text);
        }
    }
    let err = String::from_utf8_lossy(&out.stderr);
    bail!("wb-asr 失败：{err}")
}

fn run_sherpa_cli(model_dir: &str, wav_path: &str, language: &str) -> Option<Result<String>> {
    let bin = crate::shell::which_bin("sherpa-onnx-offline")
        .or_else(|| crate::shell::which_bin("sensevoice"))?;
    let tokens = Path::new(model_dir).join("sensevoice-onnx/tokens.txt");
    let model = Path::new(model_dir).join("sensevoice-onnx/model.int8.onnx");
    let out = Command::new(&bin)
        .arg("--tokens")
        .arg(&tokens)
        .arg("--sense-voice-model")
        .arg(&model)
        .arg("--language")
        .arg(language)
        .arg(wav_path)
        .output()
        .map_err(|e| anyhow::anyhow!("启动语音 CLI 失败：{e}"));
    let out = match out {
        Ok(out) => out,
        Err(e) => return Some(Err(e)),
    };
    if out.status.success() {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !text.is_empty() {
            return Some(Ok(text));
        }
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Some(Err(anyhow::anyhow!("语音 CLI 失败：{err}")))
}

fn transcribe_sensevoice(status: &SpeechStatus, wav_path: &str, language: &str) -> Result<String> {
    if status.ready
        && let Some(bin) = find_wb_asr()
    {
        match run_wb_asr(&bin, &status.model_dir, wav_path, language) {
            Ok(text) => return Ok(text),
            // Silence is a real answer. Starting another recognizer only adds delay.
            Err(err) if err.to_string().contains("未识别到语音内容") => return Err(err),
            Err(err) => log::warn!("wb-asr failed: {err}"),
        }
    }
    if let Some(result) = run_sherpa_cli(&status.model_dir, wav_path, language) {
        return result;
    }
    if !status.missing.is_empty() {
        bail!(
            "SenseVoice 模型未就绪（缺少 {}）。请在设置 → 语音输入中下载。",
            status.missing.join("、")
        );
    }
    bail!(
        "SenseVoice 模型已在 {}，但找不到可用的识别程序（wb-asr 或 sherpa-onnx-offline）。",
        status.model_dir
    )
}

/// Transcribe a WAV file with the given engine.
pub fn speech_transcribe(engine: &str, wav_path: &str, language: Option<&str>) -> Result<String> {
    let wav = Path::new(wav_path);
    if !wav.is_file() {
        bail!("录音文件不存在：{wav_path}");
    }
    let engine = normalize_engine(engine);
    let status = speech_status(&engine)?;
    let lang = language
        .map(str::trim)
        .filter(|lang| !lang.is_empty())
        .map(str::to_string)
        .unwrap_or_else(preferred_language);
    match engine.as_str() {
        ENGINE_QWENCTC => super::qwenctc::transcribe(&status, wav),
        _ => transcribe_sensevoice(&status, wav_path, &lang),
    }
}

/// Engine that should be used right now: the configured one, else whichever
/// engine has its files on disk.
pub fn speech_active_engine() -> String {
    let configured = wb_store::load_prefs().ok().and_then(|p| p.voice.engine);
    if let Some(configured) = configured.as_deref().filter(|e| !e.trim().is_empty()) {
        let configured = normalize_engine(configured);
        if speech_status(&configured).is_ok_and(|s| s.ready) {
            return configured;
        }
    }
    for info in speech_engines() {
        if speech_status(&info.id).is_ok_and(|s| s.ready) {
            return info.id;
        }
    }
    configured
        .as_deref()
        .map(normalize_engine)
        .unwrap_or_else(|| ENGINE_SENSEVOICE.into())
}
