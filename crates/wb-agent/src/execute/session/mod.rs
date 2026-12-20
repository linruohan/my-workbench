//! `session` 工具族。

use super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "session_set_model"
            | "subagent_list"
            | "subagent"
            | "list_agents"
            | "send_message"
            | "interrupt_agent"
            | "session_search"
            | "session_trace"
            | "session_event_search"
            | "session_event_read"
            | "session_event_trace"
            | "get_goal"
            | "create_goal"
            | "update_goal"
            | "memory_list"
            | "memory_add"
            | "memory_save"
            | "memory_remove"
            | "memory_forget"
            | "todo_list"
            | "todo_write"
            | "ask_user_question"
    )
}

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    _workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "session_set_model" => Ok(legacy_agent_threads_readonly()),
        "subagent_list" => {
            let prefs = load_prefs().unwrap_or_default();
            let lines: Vec<_> = prefs
                .agent
                .subagents
                .iter()
                .map(|s| {
                    let name = s.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                    let desc = s.get("description").and_then(|v| v.as_str()).unwrap_or("");
                    format!("- `{name}` {desc}")
                })
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "还没有子智能体。可在 prefs.agent.subagents 添加，或由插件注册。".into()
            } else {
                lines.join("\n")
            }))
        }
        "subagent" => Ok(legacy_agent_threads_readonly()),
        "list_agents" => {
            let thread_id = arg_str(args, &["threadId"]).unwrap_or("");
            if thread_id.is_empty() {
                return Ok(ToolResult::err_text("缺少 threadId"));
            }
            let descendants = arg_str(args, &["scope"]).is_some_and(|s| s == "descendants");
            let agents = list_managed_agents(thread_id, descendants);
            if agents.is_empty() {
                return Ok(ToolResult::ok_text("没有托管子智能体"));
            }
            let lines: Vec<_> = agents
                .into_iter()
                .map(|a| {
                    format!(
                        "- {} [{}] {} depth={} inbox={}",
                        a.id,
                        a.name,
                        a.status.as_str(),
                        a.depth,
                        a.inbox
                    )
                })
                .collect();
            Ok(ToolResult::ok_text(format!(
                "有 {} 个托管子智能体\n{}",
                lines.len(),
                lines.join("\n")
            )))
        }
        "send_message" | "interrupt_agent" => Ok(legacy_agent_threads_readonly()),
        "session_search"
        | "session_trace"
        | "session_event_search"
        | "session_event_read"
        | "session_event_trace" => query::dispatch(repo, name, args),
        "get_goal" => {
            let Some(thread_id) = resolve_thread_id(repo, args) else {
                return Ok(ToolResult::ok_text("（无 goal）"));
            };
            match get_goal(repo, &thread_id) {
                Some(g) => Ok(ToolResult::ok_text(format!(
                    "goal [{}] rounds={}/{:?} blockedAfter={} · {}",
                    g.status, g.rounds_started, g.max_rounds, g.blocked_after, g.objective
                ))),
                None => Ok(ToolResult::ok_text("（无 goal）")),
            }
        }
        "create_goal" | "update_goal" => Ok(legacy_agent_threads_readonly()),
        "memory_list" | "memory_add" | "memory_save" | "memory_remove" | "memory_forget"
        | "todo_list" | "todo_write" | "ask_user_question" => memory::dispatch(repo, name, args),
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}

mod memory;
mod query;
