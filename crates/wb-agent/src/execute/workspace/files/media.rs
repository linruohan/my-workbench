//! 工作区图片、OCR、朗读与打开。

use super::super::super::*;

pub(super) fn read_image(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let rel = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
    let root = effective_root(workspace_root)?;
    let path = safe_join(&root, rel)?;
    let info = read_image_info(&path)?;
    observe_path(&path);
    let mut text = format!(
        "{} · {} · {} bytes · {}x{} · {}",
        info.path,
        info.format,
        info.bytes,
        info.width.unwrap_or(0),
        info.height.unwrap_or(0),
        info.note
    );
    let oversized = info.note.contains("image_offload");
    let ocr_ready = ocr_status().map(|s| s.ready).unwrap_or(false);
    if oversized {
        text.push_str("\n图片超出识别预算，未做 OCR。");
    } else if ocr_ready {
        match ocr_image(&path) {
            Ok(ocr) => {
                text.push_str("\n\n文字：\n");
                text.push_str(ocr.trim());
            }
            Err(err) => text.push_str(&format!("\nOCR 失败：{err}")),
        }
    } else {
        text.push_str("\n未附带文字。可在设置中下载 PaddleOCR 后再次 read_image，或直接调用 ocr。");
    }
    Ok(ToolResult::ok_text(text))
}

pub(super) fn ocr(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let rel = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
    let root = effective_root(workspace_root)?;
    let path = safe_join(&root, rel)?;
    observe_path(&path);
    let text = wb_host::ocr_image(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(ToolResult::ok_text(text))
}

pub(super) fn speech_transcribe(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let rel = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
    let lang = args.get("language").and_then(|v| v.as_str());
    let root = effective_root(workspace_root)?;
    let path = safe_join(&root, rel)?;
    observe_path(&path);
    let engine = load_prefs()
        .ok()
        .and_then(|p| p.voice.engine)
        .unwrap_or_else(|| "sensevoice".into());
    let text = wb_host::speech_transcribe(&engine, &path.to_string_lossy(), lang)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(ToolResult::ok_text(text))
}

pub(super) fn present(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let rel = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
    let root = effective_root(workspace_root)?;
    let path = if Path::new(rel).is_absolute() {
        if !rel.starts_with(root.as_str()) {
            return Ok(ToolResult::err_text("路径必须在工作区内"));
        }
        Path::new(rel).to_path_buf()
    } else {
        safe_join(&root, rel)?
    };
    let reveal = args.get("reveal").and_then(|v| v.as_bool()).unwrap_or(true);
    present_path(&path, reveal)?;
    Ok(ToolResult::ok_text(format!(
        "已打开{}：{}",
        if reveal { "并选中" } else { "" },
        path.display()
    )))
}

pub(super) fn office_to_pdf_tool(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match office_to_pdf(args, workspace_root) {
        Ok(text) => Ok(ToolResult::ok_text(text)),
        Err(msg) => Ok(ToolResult::err_text(msg)),
    }
}
