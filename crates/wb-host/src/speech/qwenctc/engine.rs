//! Qwen CTC 引擎加载、推理与词表解码。

use super::{BLANK_ID, MEL_BINS, MEL_FRAMES, UNK_ID, VOCAB, log_mel, valid_frames};
use anyhow::{Context, Result, bail};
use base64::Engine as _;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub(super) struct Engine {
    encoder: Session,
    ctc: Session,
    tokens: Vec<Option<Vec<u8>>>,
}

fn engine_slot() -> &'static Mutex<Option<(PathBuf, Engine)>> {
    static SLOT: OnceLock<Mutex<Option<(PathBuf, Engine)>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Release the loaded engine (e.g. after its files were deleted or replaced).
pub(super) fn unload() {
    if let Ok(mut slot) = engine_slot().lock() {
        *slot = None;
    }
}

/// Load (or reuse) the engine for `dir` and hand it to `f` under the lock.
pub(super) fn with_engine<T>(dir: &Path, f: impl FnOnce(&mut Engine) -> Result<T>) -> Result<T> {
    let mut slot = engine_slot()
        .lock()
        .map_err(|_| anyhow::anyhow!("语音引擎锁损坏"))?;
    if slot.as_ref().is_none_or(|(loaded, _)| loaded != dir) {
        *slot = Some((dir.to_path_buf(), load_engine(dir)?));
    }
    let engine = &mut slot.as_mut().expect("engine was just ensured").1;
    f(engine)
}

pub(super) fn transcribe_segment(engine: &mut Engine, samples: &[f32]) -> Result<String> {
    let logits = infer(engine, samples)?;
    let token_ids = collapse(&logits);
    Ok(detokenize(&engine.tokens, &token_ids))
}

fn load_engine(dir: &Path) -> Result<Engine> {
    ort::init().commit().ok();
    let session = |name: &str| -> Result<Session> {
        let path = dir.join(name);
        if !path.is_file() {
            bail!("缺少模型文件：{}", path.display());
        }
        Session::builder()
            .context("创建 ONNX 会话构建器失败")?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .context("设置图优化级别失败")?
            .commit_from_file(&path)
            .with_context(|| format!("加载 {name} 失败"))
    };
    let encoder = session("Qwen3-ASR-Encoder.q4.onnx")?;
    let ctc = session("Qwen3-ASR-CTC.q4f16.onnx")?;
    let tokens = load_tokens(&dir.join("tokens.txt"))?;
    Ok(Engine {
        encoder,
        ctc,
        tokens,
    })
}

fn infer(engine: &mut Engine, samples: &[f32]) -> Result<Vec<f32>> {
    let mel = log_mel(samples);
    if mel.is_empty() {
        bail!("音频过短");
    }
    let mel_len = mel.len() / MEL_BINS;

    let mut padded = vec![0f32; MEL_BINS * MEL_FRAMES];
    for bin in 0..MEL_BINS {
        for frame in 0..mel_len {
            padded[bin * MEL_FRAMES + frame] = mel[bin * mel_len + frame];
        }
    }

    let enc = {
        let features = Tensor::from_array(([MEL_BINS, MEL_FRAMES], padded))
            .context("构造 input_features 失败")?;
        let length = Tensor::from_array(([1usize], vec![mel_len as i64]))
            .context("构造 feature_length 失败")?;
        let outputs = engine
            .encoder
            .run(ort::inputs!["input_features" => features, "feature_length" => length])
            .context("编码器推理失败")?;
        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .context("读取 enc_output 失败")?;
        let dim = *shape.last().context("enc_output 形状异常")? as usize;
        let total = shape.iter().map(|d| *d as usize).product::<usize>();
        (total / dim.max(1), dim, data.to_vec())
    };
    let (rows, dim, enc) = enc;
    let valid = valid_frames(mel_len).min(rows);
    if valid == 0 {
        bail!("音频过短，未能编码");
    }
    let enc = &enc[..valid * dim];

    let (shape, logits) = {
        let tensor = Tensor::from_array(([1usize, valid, dim], enc.to_vec()))
            .context("构造 enc_output 失败")?;
        let outputs = engine
            .ctc
            .run(ort::inputs!["enc_output" => tensor])
            .context("CTC 头推理失败")?;
        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .context("读取 logits 失败")?;
        (
            shape.iter().map(|d| *d as usize).collect::<Vec<_>>(),
            data.to_vec(),
        )
    };
    if shape.len() != 3 {
        bail!("CTC 输出形状异常：{shape:?}");
    }
    Ok(logits)
}

/// Greedy CTC: per-frame argmax, collapse repeats, drop blank and `<unk>`.
pub(in crate::speech) fn collapse(logits: &[f32]) -> Vec<usize> {
    if logits.is_empty() {
        return Vec::new();
    }
    if logits.len() % VOCAB != 0 {
        // Unknown vocabulary layout; nothing to decode.
        return Vec::new();
    }
    let frames = logits.len() / VOCAB;
    let mut out = Vec::with_capacity(frames);
    let mut prev = usize::MAX;
    for frame in 0..frames {
        let row = &logits[frame * VOCAB..(frame + 1) * VOCAB];
        let mut best = 0usize;
        let mut best_score = f32::NEG_INFINITY;
        for (id, &score) in row.iter().enumerate() {
            if score > best_score {
                best_score = score;
                best = id;
            }
        }
        if best == prev {
            continue;
        }
        prev = best;
        if best == BLANK_ID || best == UNK_ID {
            continue;
        }
        out.push(best);
    }
    out
}

fn detokenize(tokens: &[Option<Vec<u8>>], ids: &[usize]) -> String {
    let mut bytes = Vec::new();
    for id in ids {
        if let Some(piece) = tokens.get(*id).and_then(|t| t.as_ref()) {
            bytes.extend_from_slice(piece);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `tokens.txt` holds `<base64 raw bytes>\t<id>` per line.
fn load_tokens(path: &Path) -> Result<Vec<Option<Vec<u8>>>> {
    let raw =
        std::fs::read_to_string(path).with_context(|| format!("读取 {} 失败", path.display()))?;
    let mut tokens: Vec<Option<Vec<u8>>> = Vec::new();
    for line in raw.lines() {
        if line.is_empty() {
            continue;
        }
        let (b64, id) = match line.rsplit_once('\t') {
            Some((b64, id)) => (b64, id.trim().parse::<usize>().ok()),
            None => (line, Some(tokens.len())),
        };
        let Some(id) = id else { continue };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .unwrap_or_default();
        if tokens.len() <= id {
            tokens.resize_with(id + 1, || None);
        }
        tokens[id] = Some(bytes);
    }
    if tokens.is_empty() {
        bail!("词表为空：{}", path.display());
    }
    Ok(tokens)
}
