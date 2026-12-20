//! Local OCR: catalog, built-in ONNX runtime, and CLI fallbacks.

use anyhow::{Result, bail};
use std::path::Path;

mod catalog;
mod engine;
mod fallback;

pub use catalog::*;
use engine::try_onnx_paddle;
use fallback::{try_paddleocr_cli, try_python_rapidocr, try_tesseract};

/// Prefer built-in ONNX, then tesseract / RapidOCR Python / paddleocr CLI.
pub fn ocr_image(path: &Path) -> Result<String> {
    if !path.is_file() {
        bail!("图片不存在：{}", path.display());
    }
    if let Some(text) = try_onnx_paddle(path) {
        return Ok(text);
    }
    if let Some(text) = try_tesseract(path) {
        return Ok(text);
    }
    if let Some(text) = try_python_rapidocr(path) {
        return Ok(text);
    }
    if let Some(text) = try_paddleocr_cli(path) {
        return Ok(text);
    }
    let status = ocr_status()?;
    if status.ready {
        bail!(
            "PaddleOCR 模型已在 {}，但内置 ONNX 推理失败，且未找到 tesseract / rapidocr_onnxruntime / paddleocr CLI。",
            status.model_dir
        );
    }
    bail!(
        "OCR 未就绪：缺少 {:?}。可在设置中下载 PaddleOCR 模型，或安装 tesseract / pip install rapidocr-onnxruntime。",
        status.missing
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_four_files() {
        assert_eq!(paddleocr_files().len(), 4);
        assert!(paddleocr_files().iter().any(|f| {
            f.name == "ch_ppocr_mobile_v2.0_cls_mobile.onnx"
                && f.url.ends_with("ch_ppocr_mobile_v2.0_cls_mobile.onnx")
        }));
        assert!(
            paddleocr_files()
                .iter()
                .all(|f| !f.url.contains("ch_ptocr_mobile_v2.0_cls_infer"))
        );
    }
}
