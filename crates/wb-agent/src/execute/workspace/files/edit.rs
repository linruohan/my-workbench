//! 工作区文本替换与补丁。

use super::super::super::*;

pub(super) fn str_replace(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let rel = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
    let old = args
        .get("oldString")
        .or_else(|| args.get("old_string"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 oldString"))?;
    let new = args
        .get("newString")
        .or_else(|| args.get("new_string"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let replace_all = args
        .get("replaceAll")
        .or_else(|| args.get("replace_all"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let root = effective_root(workspace_root)?;
    let path = safe_join(&root, rel)?;
    if let Err(msg) = require_observed_for_existing(&path) {
        return Ok(ToolResult::err_text(msg));
    }
    let text = read_text(&path)?;
    if old.is_empty() {
        return Ok(ToolResult::err_text("oldString 不能为空"));
    }
    let count = text.matches(old).count();
    if count == 0 {
        return Ok(ToolResult::err_text("未找到 oldString"));
    }
    if !replace_all && count > 1 {
        return Ok(ToolResult::err_text(format!(
            "oldString 出现 {count} 次；请收窄或设 replaceAll=true"
        )));
    }
    let next = if replace_all {
        text.replace(old, new)
    } else {
        text.replacen(old, new, 1)
    };
    write_text(&path, &next)?;
    observe_path(&path);
    Ok(ToolResult::ok_text(format!(
        "已替换 {rel}（{} 处）",
        if replace_all { count } else { 1 }
    )))
}

pub(super) fn apply_patch(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let patch = args
        .get("patch")
        .or_else(|| args.get("input"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 patch"))?;
    let root = effective_root(workspace_root)?;
    let actions = parse_apply_patch(patch).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut summary = Vec::new();
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut removed = 0usize;
    let mut hunks_total = 0usize;
    for action in actions {
        match action {
            PatchAction::Add { path: rel, content } => {
                let path = safe_join(&root, &rel)?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                write_text(&path, &content)?;
                observe_path(&path);
                added += 1;
                summary.push(format!("+ {rel}"));
            }
            PatchAction::Delete { path: rel } => {
                let path = safe_join(&root, &rel)?;
                if let Err(msg) = require_observed_for_existing(&path) {
                    return Ok(ToolResult::err_text(msg));
                }
                if path.exists() {
                    std::fs::remove_file(&path)?;
                    removed += 1;
                    summary.push(format!("- {rel}"));
                } else {
                    summary.push(format!("- {rel}（不存在，跳过）"));
                }
            }
            PatchAction::Update { path: rel, hunks } => {
                let path = safe_join(&root, &rel)?;
                if let Err(msg) = require_observed_for_existing(&path) {
                    return Ok(ToolResult::err_text(msg));
                }
                let text = read_text(&path)?;
                let next = apply_hunks(&text, &hunks).map_err(|e| anyhow::anyhow!("{e}"))?;
                write_text(&path, &next)?;
                observe_path(&path);
                updated += 1;
                hunks_total += hunks.len();
                summary.push(format!("~ {rel}（{} hunk）", hunks.len()));
            }
        }
    }
    let mut counts = Vec::new();
    if added > 0 {
        counts.push(format!("新增 {added}"));
    }
    if updated > 0 {
        counts.push(format!("修改 {updated}（{hunks_total} 处）"));
    }
    if removed > 0 {
        counts.push(format!("删除 {removed}"));
    }
    let head = if counts.is_empty() {
        "没有变更".to_string()
    } else {
        counts.join(" · ")
    };
    Ok(ToolResult::ok_text(format!(
        "已应用补丁：{head}\n{}",
        summary.join("\n")
    )))
}

pub(super) fn str_replace_editor(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let command = args
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let rel = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 path"))?;
    let root = effective_root(workspace_root)?;
    let path = safe_join(&root, rel)?;
    match command.as_str() {
        "view" => {
            let text = read_text(&path)?;
            observe_path(&path);
            let numbered = number_lines(&text, args.get("view_range"));
            Ok(ToolResult::ok_text(numbered))
        }
        "create" => {
            let content = args
                .get("file_text")
                .or_else(|| args.get("fileText"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if path.exists() {
                if let Err(msg) = require_observed_for_existing(&path) {
                    return Ok(ToolResult::err_text(msg));
                }
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            write_text(&path, content)?;
            observe_path(&path);
            Ok(ToolResult::ok_text(format!("已创建 {rel}")))
        }
        "str_replace" => {
            if let Err(msg) = require_observed_for_existing(&path) {
                return Ok(ToolResult::err_text(msg));
            }
            let old = args
                .get("old_str")
                .or_else(|| args.get("oldStr"))
                .or_else(|| args.get("oldString"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 old_str"))?;
            let new = args
                .get("new_str")
                .or_else(|| args.get("newStr"))
                .or_else(|| args.get("newString"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let text = read_text(&path)?;
            let count = text.matches(old).count();
            if count == 0 {
                return Ok(ToolResult::err_text("未找到 old_str"));
            }
            if count > 1 {
                return Ok(ToolResult::err_text(format!(
                    "old_str 出现 {count} 次，请收窄"
                )));
            }
            write_text(&path, &text.replacen(old, new, 1))?;
            observe_path(&path);
            Ok(ToolResult::ok_text(format!("已替换 {rel}")))
        }
        "insert" => {
            if let Err(msg) = require_observed_for_existing(&path) {
                return Ok(ToolResult::err_text(msg));
            }
            let insert_line = args
                .get("insert_line")
                .or_else(|| args.get("insertLine"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            let new = args
                .get("new_str")
                .or_else(|| args.get("newStr"))
                .or_else(|| args.get("file_text"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let text = read_text(&path)?;
            let mut lines: Vec<&str> = text.lines().collect();
            let at = insert_line.min(lines.len());
            lines.insert(at, new);
            let mut out = lines.join("\n");
            if text.ends_with('\n') {
                out.push('\n');
            }
            write_text(&path, &out)?;
            observe_path(&path);
            Ok(ToolResult::ok_text(format!("已在 {rel} 第 {at} 行后插入")))
        }
        other => Ok(ToolResult::err_text(format!(
            "未知 command：{other}（view/create/str_replace/insert）"
        ))),
    }
}
