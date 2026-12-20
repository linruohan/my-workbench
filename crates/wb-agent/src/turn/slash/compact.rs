//! 会话历史压缩。

use super::super::*;

/// Fold older turns into one system summary, keeping the most recent `keep_recent`.
/// Returns how many messages were replaced, 0 when nothing changed.
pub fn compact_thread_history(
    repo: &mut MemoryWorkbenchRepository,
    thread_id: &str,
    keep_recent: usize,
) -> usize {
    let history = repo.messages_for_thread(thread_id);
    if history.len() <= keep_recent.max(2) {
        return 0;
    }
    let split = history.len() - keep_recent.max(2);
    let (older, kept) = history.split_at(split);
    let Some(first_kept) = kept.first() else {
        return 0;
    };
    // Nothing but an existing summary would be folded again.
    if older.iter().all(|m| matches!(m.role, AgentRole::System)) {
        return 0;
    }

    let mut lines: Vec<String> = Vec::new();
    let mut user_turns = 0usize;
    let mut tool_calls = 0usize;
    for m in older {
        match m.role {
            AgentRole::User => {
                user_turns += 1;
                lines.push(format!("- 用户：{}", clip_line(&m.content, 120)));
            }
            AgentRole::Assistant => {
                if !m.content.trim().is_empty() {
                    lines.push(format!("- 助手：{}", clip_line(&m.content, 160)));
                }
            }
            AgentRole::Tool => {
                tool_calls += 1;
            }
            AgentRole::System => {}
        }
    }
    // Keep the digest small: the tail of the conversation matters most.
    const MAX_LINES: usize = 24;
    if lines.len() > MAX_LINES {
        lines = lines.split_off(lines.len() - MAX_LINES);
        lines.insert(0, "（更早的内容已省略）".to_string());
    }

    let content = format!(
        "【上下文摘要】此前 {} 条消息、{} 轮用户输入、{} 次工具调用。\n{}",
        older.len(),
        user_turns,
        tool_calls,
        lines.join("\n")
    );

    let summary = AgentMessage {
        id: create_id(now_ms()),
        thread_id: thread_id.to_string(),
        role: AgentRole::System,
        content,
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        duration_ms: None,
        created_at: first_kept.created_at.saturating_sub(1),
    };
    let replaced: Vec<String> = older.iter().map(|m| m.id.clone()).collect();
    repo.compact_agent_history(thread_id, summary, &replaced);
    older.len()
}

pub(in crate::turn) fn clip_line(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= limit {
        flat
    } else {
        let head: String = flat.chars().take(limit).collect();
        format!("{head}…")
    }
}
