//! 工具执行共用的路径、解析、计时与本机调用。

use super::*;

pub(in crate::execute) fn safe_join(root: &str, rel: &str) -> Result<std::path::PathBuf> {
    if rel.split(['/', '\\']).any(|p| p == "..") {
        anyhow::bail!("路径越界：不允许 ..");
    }
    Ok(Path::new(root).join(rel))
}

pub(in crate::execute) fn effective_root(workspace_root: Option<&str>) -> Result<String> {
    if let Some(cwd) = resolve_agent_cwd(workspace_root) {
        return Ok(cwd.to_string_lossy().to_string());
    }
    workspace_root
        .map(|s| s.to_string())
        .ok_or_else(|| anyhow::anyhow!("未绑定工作区"))
}

pub(in crate::execute) fn legacy_agent_threads_readonly() -> ToolResult {
    ToolResult::err_text("旧 Agent 线程只读。主聊天请使用 Hadron 会话。")
}

pub(in crate::execute) fn resolve_thread_id(
    repo: &MemoryWorkbenchRepository,
    args: &Value,
) -> Option<String> {
    args.get("threadId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| repo.list_agent_threads().into_iter().next().map(|t| t.id))
}

/// 1-based seq list; when `before_last_user`, cut off at the last user message (exclusive).
pub(in crate::execute) fn thread_events(
    repo: &MemoryWorkbenchRepository,
    thread_id: &str,
    before_last_user: bool,
) -> Vec<(usize, AgentMessage)> {
    let mut msgs = repo.messages_for_thread(thread_id);
    if before_last_user {
        if let Some(pos) = msgs
            .iter()
            .rposition(|m| matches!(m.role, wb_domain::AgentRole::User))
        {
            msgs.truncate(pos);
        }
    }
    msgs.into_iter()
        .enumerate()
        .map(|(i, m)| (i + 1, m))
        .collect()
}

pub(in crate::execute) fn format_event(seq: usize, m: &AgentMessage) -> String {
    let role = format!("{:?}", m.role).to_lowercase();
    let tool = m
        .tool_name
        .as_deref()
        .map(|n| format!(" tool={n}"))
        .unwrap_or_default();
    let call = m
        .tool_call_id
        .as_deref()
        .map(|id| format!(" call={id}"))
        .unwrap_or_default();
    format!("#{seq} [{role}]{tool}{call}\n{}", m.content)
}

pub(in crate::execute) fn number_lines(text: &str, view_range: Option<&Value>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let (start, end) = match view_range {
        Some(Value::Array(arr)) if arr.len() >= 2 => {
            let a = arr[0].as_u64().unwrap_or(1).max(1) as usize;
            let b = arr[1].as_i64().unwrap_or(lines.len() as i64);
            let end = if b < 0 {
                lines.len()
            } else {
                (b as usize).min(lines.len())
            };
            (a.min(lines.len().saturating_add(1)), end)
        }
        _ => (1, lines.len()),
    };
    if lines.is_empty() {
        return "（空文件）".into();
    }
    let start = start.max(1);
    let end = end.max(start.saturating_sub(1)).min(lines.len());
    lines[start.saturating_sub(1)..end]
        .iter()
        .enumerate()
        .map(|(i, line)| format!("{:>6}|{}", start + i, line))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn all_tools() -> Vec<ToolSpec> {
    let mut tools = builtin_host_tools();
    tools.extend(workspace_tools());
    tools
}

pub fn find_tool(name: &str) -> Option<ToolSpec> {
    all_tools().into_iter().find(|t| t.name == name)
}

pub fn check_gate(name: &str, mode: AgentPermissionMode) -> ToolGate {
    let effect = find_tool(name)
        .map(|t| t.effect)
        .unwrap_or(ToolEffect::Write);
    gate_tool(effect, mode)
}

/// Apply a session's stored working directory before tools run.
/// Only an explicit `threadId` is honored, so calls that omit it keep the
/// process cwd the caller already set.
pub(in crate::execute) fn bind_persisted_cwd(repo: &MemoryWorkbenchRepository, args: &Value) {
    let Some(thread_id) = args.get("threadId").and_then(|v| v.as_str()) else {
        return;
    };
    let cwd = repo
        .get_agent_thread(thread_id)
        .and_then(|thread| thread.cwd.clone())
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_dir());
    set_agent_cwd(cwd);
}

pub(in crate::execute) fn arg_str<'a>(args: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
        args.get(*k)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

mod host;
mod schedule;
mod tasks;
mod timer;

pub(in crate::execute) use host::*;
pub(in crate::execute) use schedule::*;
pub(in crate::execute) use tasks::*;
pub(in crate::execute) use timer::*;
