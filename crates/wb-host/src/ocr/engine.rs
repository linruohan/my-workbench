//! 内置 PaddleOCR ONNX 引擎。

use super::catalog::ocr_status;
use anyhow::{Context, Result};
use paddle_ocr_rs::ocr_lite::OcrLite;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

fn ocr_engine() -> &'static Mutex<Option<OcrLite>> {
    static ENGINE: OnceLock<Mutex<Option<OcrLite>>> = OnceLock::new();
    ENGINE.get_or_init(|| Mutex::new(None))
}

fn ensure_onnx_engine(dir: &Path) -> Result<()> {
    let mut slot = ocr_engine()
        .lock()
        .map_err(|_| anyhow::anyhow!("OCR 引擎锁损坏"))?;
    if slot.is_some() {
        return Ok(());
    }
    let det = dir.join("PP-OCRv6_det_small.onnx");
    let cls = dir.join("ch_ppocr_mobile_v2.0_cls_mobile.onnx");
    let rec = dir.join("PP-OCRv6_rec_small.onnx");
    let dict = dir.join("ppocrv6_dict.txt");
    // load-dynamic：确保运行时已加载 onnxruntime.dll
    let _ = ort::init().commit();
    let mut ocr = OcrLite::new();
    ocr.init_models_with_dict(
        det.to_str().context("det 路径无效")?,
        cls.to_str().context("cls 路径无效")?,
        rec.to_str().context("rec 路径无效")?,
        dict.to_str().context("dict 路径无效")?,
        2,
    )
    .map_err(|e| anyhow::anyhow!("初始化 PaddleOCR ONNX 失败：{e}"))?;
    *slot = Some(ocr);
    Ok(())
}

pub(super) fn try_onnx_paddle(path: &Path) -> Option<String> {
    let status = ocr_status().ok()?;
    if !status.ready {
        return None;
    }
    let dir = PathBuf::from(&status.model_dir);
    if let Err(e) = ensure_onnx_engine(&dir) {
        log::warn!("OCR ONNX init failed: {e}");
        return None;
    }
    let mut slot = ocr_engine().lock().ok()?;
    let ocr = slot.as_mut()?;
    let img = path.to_str()?;
    match ocr.detect_from_path(img, 50, 1024, 0.5, 0.3, 1.6, false, false) {
        Ok(res) => {
            let text = res
                .text_blocks
                .iter()
                .map(|b| b.text.trim())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            Some(if text.is_empty() {
                "没有识别到文字。".into()
            } else {
                text
            })
        }
        Err(e) => {
            log::warn!("OCR ONNX detect failed: {e}");
            None
        }
    }
}
