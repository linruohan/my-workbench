//! 斜杠调用解析与内置回复。

use super::super::*;
use super::SLASH_COMMANDS;

pub(in crate::turn) fn parse_slash_invocation(text: &str) -> Option<(&'static str, Value)> {
    let t = text.trim();
    for cmd in SLASH_COMMANDS {
        // UI-only composer commands are handled by AgentPane before the turn loop.
        if matches!(
            cmd.invoke,
            "/goal" | "/clear" | "/rename" | "/retry" | "/compact"
        ) {
            continue;
        }
        if t == cmd.invoke || t.starts_with(&format!("{} ", cmd.invoke)) {
            let rest = t[cmd.invoke.len()..].trim();
            let args = match cmd.tool {
                "ui_open" => json!({ "view": rest }),
                "search" => json!({ "query": rest }),
                _ => json!({}),
            };
            return Some((cmd.tool, args));
        }
    }
    // /goal [status|clear] — map to get_goal / update_goal
    if t == "/goal" || t.starts_with("/goal ") {
        let rest = t.trim_start_matches("/goal").trim();
        return match rest {
            "" | "status" => Some(("get_goal", json!({}))),
            "clear" => Some(("update_goal", json!({ "action": "clear" }))),
            "pause" => Some(("update_goal", json!({ "action": "pause" }))),
            "resume" => Some(("update_goal", json!({ "action": "resume" }))),
            other if other.starts_with("create ") => Some((
                "create_goal",
                json!({ "objective": other.trim_start_matches("create ").trim() }),
            )),
            other => Some(("create_goal", json!({ "objective": other }))),
        };
    }
    None
}

pub(in crate::turn) fn builtin_reply(user_text: &str, repo: &MemoryWorkbenchRepository) -> String {
    let tasks = repo.list_tasks();
    let open = tasks.iter().filter(|t| !t.is_done).count();
    let memories = wb_store::load_prefs()
        .ok()
        .map(|p| p.agent.memories)
        .unwrap_or_default();
    let mem = if memories.is_empty() {
        String::new()
    } else {
        format!(
            "\n\n记忆：\n{}",
            memories
                .iter()
                .take(8)
                .enumerate()
                .map(|(i, m)| format!("{}. {m}", i + 1))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };
    format!(
        "（内置通道）已收到：{}\n\n当前未完成任务 {open} 条。可用斜杠：/task_list /project_list /tag_list /note_list /schedule_list /notification_list /ui_open <view> /search <q> /host_tool_list{mem}",
        user_text.trim()
    )
}
