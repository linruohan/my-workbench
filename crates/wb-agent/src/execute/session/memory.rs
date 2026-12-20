//! 记忆、待办与向用户提问。

use super::super::*;

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
) -> Result<ToolResult> {
    match name {
        "memory_list" => {
            let prefs = load_prefs().unwrap_or_default();
            let lines: Vec<_> = prefs
                .agent
                .memories
                .iter()
                .enumerate()
                .map(|(i, m)| format!("{}. {m}", i + 1))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无记忆）".into()
            } else {
                lines.join("\n")
            }))
        }
        "memory_add" | "memory_save" => {
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                return Ok(ToolResult::err_text("记忆内容不能为空"));
            }
            update_prefs(|prefs| {
                if !prefs.agent.memories.iter().any(|m| m == text) {
                    prefs.agent.memories.push(text.to_string());
                }
                Ok(())
            })?;
            Ok(ToolResult::ok_text(format!("已记住：{text}")))
        }
        "memory_remove" | "memory_forget" => {
            let result = update_prefs(|prefs| {
                let before = prefs.agent.memories.len();
                if let Some(idx) = args.get("index").and_then(|v| v.as_u64()) {
                    let i = idx.saturating_sub(1) as usize;
                    if i < prefs.agent.memories.len() {
                        prefs.agent.memories.remove(i);
                    }
                } else if let Some(text) = args.get("text").and_then(|v| v.as_str()) {
                    prefs.agent.memories.retain(|m| m != text);
                } else {
                    return Ok(ToolResult::err_text("需要 index 或 text"));
                }
                Ok(ToolResult::ok_text(format!(
                    "已删除 {} 条记忆",
                    before.saturating_sub(prefs.agent.memories.len())
                )))
            })?;
            Ok(result)
        }
        "todo_list" => {
            let Some(thread_id) = resolve_thread_id(repo, args) else {
                return Ok(ToolResult::ok_text("（无待办）"));
            };
            let lines: Vec<_> = list_todos(repo, &thread_id)
                .into_iter()
                .map(|t| format!("- [{}] {} ({})", t.status, t.content, t.id))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无待办）".into()
            } else {
                lines.join("\n")
            }))
        }
        "todo_write" => Ok(legacy_agent_threads_readonly()),
        "ask_user_question" => {
            let question = args
                .get("question")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if question.is_empty() {
                return Ok(ToolResult::err_text("问题不能为空"));
            }
            let timed = args
                .get("mode")
                .and_then(|v| v.as_str())
                .is_some_and(|m| m.eq_ignore_ascii_case("timed"));
            let secs = args
                .get("timeout")
                .or_else(|| args.get("seconds"))
                .and_then(|v| v.as_u64())
                .unwrap_or(60)
                .clamp(5, 600);
            let body = if timed {
                format!("（{secs}s 超时后请自行继续）{question}")
            } else {
                question.to_string()
            };
            repo.push_notification(NotificationKind::System, "Agent 提问", &body, None);
            if timed {
                Ok(ToolResult::ok_text(format!(
                    "已向用户提问（通知中心，约 {secs}s 超时）：{question}\n若用户未及时回复，请按合理默认继续。"
                )))
            } else {
                Ok(ToolResult::ok_text(format!(
                    "已向用户提问（见通知中心）：{question}"
                )))
            }
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
