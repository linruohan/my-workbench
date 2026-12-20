//! 工作区文件、搜索与预览工具。

use super::super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "read"
            | "write"
            | "str_replace"
            | "edit"
            | "apply_patch"
            | "str_replace_editor"
            | "read_image"
            | "ocr"
            | "speech_transcribe"
            | "present"
            | "office_to_pdf"
            | "glob"
            | "grep"
            | "worktree_open"
            | "worktree_diff"
            | "working_directory"
    )
}

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "read" => {
            let rel = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
            let root = effective_root(workspace_root)?;
            let path = safe_join(&root, rel)?;
            let text = read_text(&path)?;
            observe_path(&path);
            Ok(ToolResult::ok_text(text))
        }
        "write" => {
            let rel = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let root = effective_root(workspace_root)?;
            let path = safe_join(&root, rel)?;
            if let Err(msg) = require_observed_for_existing(&path) {
                return Ok(ToolResult::err_text(msg));
            }
            write_text(&path, content)?;
            observe_path(&path);
            Ok(ToolResult::ok_text(format!("已写入 {rel}")))
        }
        "str_replace" | "edit" => edit::str_replace(repo, args, workspace_root),
        "apply_patch" => edit::apply_patch(repo, args, workspace_root),
        "str_replace_editor" => edit::str_replace_editor(repo, args, workspace_root),
        "read_image" => media::read_image(repo, args, workspace_root),
        "ocr" => media::ocr(repo, args, workspace_root),
        "speech_transcribe" => media::speech_transcribe(repo, args, workspace_root),
        "present" => media::present(repo, args, workspace_root),
        "office_to_pdf" => media::office_to_pdf_tool(repo, args, workspace_root),
        "glob" => search::glob(repo, args, workspace_root),
        "grep" => search::grep(repo, args, workspace_root),
        "worktree_open" => search::worktree_open(repo, args, workspace_root),
        "worktree_diff" => search::worktree_diff(repo, args, workspace_root),
        "working_directory" => search::working_directory(repo, args, workspace_root),
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}

mod edit;
mod media;
mod search;
