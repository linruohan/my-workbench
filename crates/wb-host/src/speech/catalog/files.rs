//! 各引擎需要的模型文件清单。

use super::engine_eq;
use super::*;

pub fn sensevoice_files() -> Vec<SpeechFileSpec> {
    const HF: &str = "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/2365baeacb507f821a0c8120fcee3d484dba7a07";
    const MIRROR: &str = "https://hf-mirror.com/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/2365baeacb507f821a0c8120fcee3d484dba7a07";
    // Only the model and its vocabulary are read; `wb-asr` does not load a VAD,
    // so requiring one here would make users download an unused 1.8 MB file.
    vec![
        SpeechFileSpec::new(
            "model.int8.onnx",
            "sensevoice-onnx/model.int8.onnx",
            &format!("{HF}/model.int8.onnx"),
            &format!("{MIRROR}/model.int8.onnx"),
            200_000_000,
            239_233_841,
            Some("c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51"),
        ),
        SpeechFileSpec::new(
            "tokens.txt",
            "sensevoice-onnx/tokens.txt",
            &format!("{HF}/tokens.txt"),
            &format!("{MIRROR}/tokens.txt"),
            100_000,
            315_894,
            Some("f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc"),
        ),
    ]
}

/// Qwen3-ASR (1.7B encoder, q4) + CTC head (a7_avg5, q4f16) + compact byte vocab.
pub fn qwenctc_files() -> Vec<SpeechFileSpec> {
    const HF: &str = "https://huggingface.co/JazerJu/glm-asr-ctc-bench/resolve/main";
    const MIRROR: &str = "https://hf-mirror.com/JazerJu/glm-asr-ctc-bench/resolve/main";
    let spec = |name: &str, url_path: &str, min: u64, exact: u64, sha: &str| {
        SpeechFileSpec::new(
            name,
            name,
            &format!("{HF}/{url_path}"),
            &format!("{MIRROR}/{url_path}"),
            min,
            exact,
            Some(sha),
        )
    };
    vec![
        spec(
            "Qwen3-ASR-Encoder.q4.onnx",
            "qwen-ctc/Qwen3-ASR-Encoder.q4.onnx",
            150_000_000,
            185_873_181,
            "23a3ae24a20fb278da2b4a72d2210602499739f270c7a394c012f24f8f99ed4f",
        ),
        spec(
            "Qwen3-ASR-CTC.q4f16.onnx",
            "qwen-ctc-a7avg5/Qwen3-ASR-CTC.q4f16.onnx",
            30_000_000,
            44_628_958,
            "9c55e9426f660280e24136861f0a1bc4503b6a4aec657beddcbb5cd01a49c719",
        ),
        spec(
            "tokens.txt",
            "qwen-ctc/tokens.txt",
            500_000,
            1_158_892,
            "398d85aa68f9e49335ef933672f31fe0a107fdf7ab35568cd2172ec93952b98e",
        ),
    ]
}

pub(in crate::speech) fn files_for(engine: &str) -> Vec<SpeechFileSpec> {
    if engine_eq(engine, ENGINE_QWENCTC) {
        qwenctc_files()
    } else {
        sensevoice_files()
    }
}
