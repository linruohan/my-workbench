//! 工作区 shell、任务与网页工具。

use super::super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "shell"
            | "bash"
            | "pwsh"
            | "load_workspace_dependencies"
            | "job_start"
            | "job_output"
            | "job_list"
            | "job_kill"
            | "web_fetch"
            | "web_search"
    )
}

pub(super) fn dispatch(
    _repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "shell" => {
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 command"))?;
            if let Some(reason) = shell_command_block_reason(command) {
                return Ok(ToolResult::err_text(reason));
            }
            let root = effective_root(workspace_root).ok();
            let result = run_shell_in(command, root.as_deref(), workspace_root, 120)?;
            let raw = format!("exit {}\n{}\n{}", result.code, result.stdout, result.stderr);
            let content = maybe_spill(root.as_deref().map(Path::new), "shell", raw);
            Ok(ToolResult {
                ok: result.code == 0,
                content,
                open_view: None,
            })
        }
        "bash" | "pwsh" => {
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 command"))?;
            if let Some(reason) = shell_command_block_reason(command) {
                return Ok(ToolResult::err_text(reason));
            }
            let root = effective_root(workspace_root).ok();
            let kind = if name == "bash" { "bash" } else { "pwsh" };
            let result = match run_shell_kind(kind, command, root.as_deref(), workspace_root, 120) {
                Ok(r) => r,
                Err(e) => {
                    return Ok(ToolResult::err_text(format!(
                        "{kind} 不可用或执行失败：{e}"
                    )));
                }
            };
            let raw = format!("exit {}\n{}\n{}", result.code, result.stdout, result.stderr);
            let content = maybe_spill(root.as_deref().map(Path::new), kind, raw);
            Ok(ToolResult {
                ok: result.code == 0,
                content,
                open_view: None,
            })
        }
        "load_workspace_dependencies" => {
            let lines: Vec<_> = probe_workspace_dependencies()
                .into_iter()
                .map(|(name, path)| match path {
                    Some(p) => format!("- {name}: {p}"),
                    None => format!("- {name}: （未找到）"),
                })
                .collect();
            Ok(ToolResult::ok_text(lines.join("\n")))
        }
        "job_start" => {
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 command"))?;
            if let Some(reason) = shell_command_block_reason(command) {
                return Ok(ToolResult::err_text(reason));
            }
            let root = effective_root(workspace_root).ok();
            let id = global_jobs().start(command, root.as_deref(), workspace_root)?;
            Ok(ToolResult::ok_text(format!("已启动后台任务 {id}")))
        }
        "job_output" => {
            let id = args
                .get("jobId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 jobId"))?;
            match global_jobs().output(id) {
                Some((out, code)) => {
                    let root = effective_root(workspace_root).ok();
                    let body = maybe_spill(root.as_deref().map(Path::new), "job", out);
                    Ok(ToolResult::ok_text(format!("code={code:?}\n{body}")))
                }
                None => Ok(ToolResult::err_text("任务不存在")),
            }
        }
        "job_list" => {
            let lines: Vec<_> = global_jobs()
                .list()
                .into_iter()
                .map(|j| {
                    format!(
                        "- {} [{}] code={:?} · {}",
                        j.id,
                        if j.done { "done" } else { "run" },
                        j.code,
                        j.command
                    )
                })
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无后台任务）".into()
            } else {
                lines.join("\n")
            }))
        }
        "job_kill" => {
            let id = args
                .get("jobId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 jobId"))?;
            if global_jobs().kill(id) {
                Ok(ToolResult::ok_text(format!("已终止 {id}")))
            } else {
                Ok(ToolResult::err_text("任务不存在"))
            }
        }
        "web_fetch" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 url"))?;
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Ok(ToolResult::err_text("仅支持 http/https"));
            }
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let result = rt.block_on(web_fetch(url, None))?;
            let mut body = result.body;
            if result.truncated {
                body.push_str("\n…[truncated]");
            }
            let root = effective_root(workspace_root).ok();
            let raw = format!(
                "HTTP {} · {}\n{}",
                result.status,
                result.content_type.unwrap_or_else(|| "unknown".into()),
                body
            );
            let content = maybe_spill(root.as_deref().map(Path::new), "web_fetch", raw);
            Ok(ToolResult {
                ok: result.status < 400,
                content,
                open_view: None,
            })
        }
        "web_search" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if query.is_empty() {
                return Ok(ToolResult::err_text("缺少 query"));
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(5)
                .clamp(1, 10) as usize;
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let hits = rt.block_on(web_search(query, None, limit))?;
            let lines: Vec<_> = hits
                .into_iter()
                .enumerate()
                .map(|(i, h)| format!("{}. {} · {}\n   {}", i + 1, h.title, h.url, h.snippet))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无搜索结果；网络或页面结构可能变化）".into()
            } else {
                lines.join("\n")
            }))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
