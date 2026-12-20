//! 工作区搜索、worktree 与工作目录。

use super::super::super::*;

pub(super) fn glob(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .unwrap_or("*")
        .to_lowercase();
    let root = effective_root(workspace_root)?;
    let entries = list_files_recursive(Path::new(&root), 500)?;
    let lines: Vec<_> = entries
        .into_iter()
        .filter(|e| {
            let rel = e.relative.to_lowercase();
            if pattern == "*" || pattern == "**/*" {
                true
            } else if let Some(ext) = pattern.strip_prefix("*.") {
                rel.ends_with(&format!(".{ext}"))
            } else {
                rel.contains(&pattern.trim_matches('*').to_string())
            }
        })
        .take(100)
        .map(|e| e.relative)
        .collect();
    Ok(ToolResult::ok_text(if lines.is_empty() {
        "（无匹配文件）".into()
    } else {
        lines.join("\n")
    }))
}

pub(super) fn grep(
    _repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("缺少 pattern"))?;
    let sub = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let root = effective_root(workspace_root)?;
    let base = if sub.is_empty() {
        Path::new(&root).to_path_buf()
    } else {
        safe_join(&root, sub)?
    };
    const INLINE_LIMIT: usize = 250;
    const CAPTURE_LIMIT: usize = 2000;
    let entries = list_files_recursive(&base, 500)?;
    let mut hits = Vec::new();
    'outer: for e in entries {
        if e.is_dir {
            continue;
        }
        let Ok(text) = read_text(Path::new(&e.path)) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if line.contains(pattern) {
                hits.push(format!("{}:{}:{}", e.relative, i + 1, line.trim()));
                if hits.len() >= CAPTURE_LIMIT {
                    break 'outer;
                }
            }
        }
    }
    if hits.is_empty() {
        return Ok(ToolResult::ok_text("（无匹配）"));
    }
    if hits.len() <= INLINE_LIMIT {
        return Ok(ToolResult::ok_text(hits.join("\n")));
    }
    let _ = cleanup_tool_spill(Path::new(&root));
    let msg = maybe_spill(Some(Path::new(&root)), "grep", hits.join("\n"));
    Ok(ToolResult::ok_text(msg))
}

pub(super) fn worktree_open(
    repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let ws = workspace_root.ok_or_else(|| anyhow::anyhow!("未绑定工作区"))?;
    let slug = args
        .get("threadId")
        .and_then(|v| v.as_str())
        .unwrap_or("session");
    let dest = ensure_session_worktree(Path::new(ws), slug)?;
    let shown = dest.display().to_string();
    set_agent_cwd(Some(dest));
    if let Some(thread_id) = args.get("threadId").and_then(|v| v.as_str()) {
        repo.set_thread_cwd(thread_id, Some(shown.clone()));
    }
    Ok(ToolResult::ok_text(format!(
        "已打开 worktree，后续改动只落在这里，不会自动合并：{shown}"
    )))
}

pub(super) fn worktree_diff(
    _repo: &mut MemoryWorkbenchRepository,
    _args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let root = effective_root(workspace_root)?;
    let Some(snap) = git_snapshot(Path::new(&root)) else {
        return Ok(ToolResult::err_text("当前目录不是 git 工作区"));
    };
    if snap.changes.is_empty() {
        return Ok(ToolResult::ok_text(format!(
            "{} · 无未提交改动",
            snap.branch
        )));
    }
    let lines: Vec<_> = snap
        .changes
        .iter()
        .take(80)
        .map(|c| format!("{} {}", c.status, c.path))
        .collect();
    Ok(ToolResult::ok_text(format!(
        "{} · {} 个改动\n{}",
        snap.branch,
        snap.changes.len(),
        lines.join("\n")
    )))
}

pub(super) fn working_directory(
    repo: &mut MemoryWorkbenchRepository,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    if path.trim().is_empty() {
        let cur = resolve_agent_cwd(workspace_root)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| workspace_root.unwrap_or("（未设置）").to_string());
        return Ok(ToolResult::ok_text(format!("当前工作目录：{cur}")));
    }
    let ws = workspace_root.ok_or_else(|| anyhow::anyhow!("未绑定工作区"))?;
    let next = if Path::new(path).is_absolute() {
        if !path.starts_with(ws) {
            return Ok(ToolResult::err_text("工作目录必须在工作区内"));
        }
        Path::new(path).to_path_buf()
    } else {
        safe_join(ws, path)?
    };
    set_agent_cwd(Some(next.clone()));
    if let Some(thread_id) = args.get("threadId").and_then(|v| v.as_str()) {
        repo.set_thread_cwd(thread_id, Some(next.display().to_string()));
    }
    Ok(ToolResult::ok_text(format!(
        "已设置工作目录：{}",
        next.display()
    )))
}
