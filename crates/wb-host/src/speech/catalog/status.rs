//! 模型目录检查与运行时就绪状态。

use super::super::hash::check_file;
use super::*;
use anyhow::Result;
use std::path::PathBuf;
use wb_store::ensure_data_dir;

pub fn speech_model_dir(engine: &str) -> Result<PathBuf> {
    Ok(ensure_data_dir()?
        .join("models")
        .join(normalize_engine(engine)))
}

/// Check one engine directory without downloading anything.
pub fn speech_status(engine: &str) -> Result<SpeechStatus> {
    let engine = normalize_engine(engine);
    let dir = speech_model_dir(&engine)?;
    let specs = files_for(&engine);
    let files: Vec<_> = specs.iter().map(|spec| check_file(&dir, spec)).collect();
    let missing: Vec<String> = files
        .iter()
        .filter(|f| !f.ok())
        .map(|f| f.name.clone())
        .collect();
    let files_ok = !specs.is_empty() && missing.is_empty();
    // SenseVoice runs in `wb-asr`, so verified files alone are not enough.
    let runtime_missing = files_ok && engine != ENGINE_QWENCTC && !sensevoice_runtime_available();
    let ready = files_ok && !runtime_missing;
    let present_bytes = files.iter().filter(|f| f.ok()).map(|f| f.bytes).sum();
    let total_bytes = sum_bytes(&specs);
    let message = if !dir.exists() {
        Some(format!("模型目录不存在：{}", dir.display()))
    } else if runtime_missing {
        Some("模型文件已就绪，但找不到 wb-asr 运行时；请重新安装应用或构建 wb-asr。".to_string())
    } else if ready {
        Some(match engine.as_str() {
            ENGINE_QWENCTC => "本地资源已就绪，识别引擎内置于应用".into(),
            _ => ready_message(),
        })
    } else {
        let broken: Vec<_> = files
            .iter()
            .filter(|f| f.present && !f.ok())
            .map(|f| f.name.clone())
            .collect();
        Some(if broken.is_empty() {
            format!("缺少 {} 个模型文件，可一键下载", missing.len())
        } else {
            format!(
                "缺少 {} 个文件，另有 {} 个需重新下载：{}",
                missing.len() - broken.len(),
                broken.len(),
                broken.join("、")
            )
        })
    };
    Ok(SpeechStatus {
        engine,
        ready,
        model_dir: dir.to_string_lossy().to_string(),
        missing,
        files,
        present_bytes,
        total_bytes,
        runtime_missing,
        message,
    })
}

/// Whether any SenseVoice backend can be launched.
fn sensevoice_runtime_available() -> bool {
    find_wb_asr().is_some()
        || crate::shell::which_bin("sherpa-onnx-offline").is_some()
        || crate::shell::which_bin("sensevoice").is_some()
}

fn ready_message() -> String {
    if find_wb_asr().is_some() {
        "模型已就绪（wb-asr）".into()
    } else if crate::shell::which_bin("sherpa-onnx-offline").is_some() {
        "模型已就绪（sherpa-onnx-offline CLI）".into()
    } else {
        "模型已就绪；请构建/安装 wb-asr，或安装 sherpa-onnx-offline CLI".into()
    }
}

/// Status of every supported engine.
pub fn speech_status_all() -> Vec<SpeechStatus> {
    speech_engines()
        .into_iter()
        .filter_map(|info| speech_status(&info.id).ok())
        .collect()
}

pub(in crate::speech) fn find_wb_asr() -> Option<PathBuf> {
    if let Some(p) = crate::shell::which_bin("wb-asr") {
        return Some(PathBuf::from(p));
    }
    let exe_name = if cfg!(windows) {
        "wb-asr.exe"
    } else {
        "wb-asr"
    };
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        let sibling = dir.join(exe_name);
        if sibling.is_file() {
            return Some(sibling);
        }
        for up in [dir.to_path_buf(), dir.join(".."), dir.join("../..")] {
            for profile in ["debug", "release"] {
                let cand = up.join(profile).join(exe_name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}
