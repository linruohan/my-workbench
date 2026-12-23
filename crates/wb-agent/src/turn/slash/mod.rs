//! 斜杠命令、排队与内置回复。

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommand {
    pub invoke: &'static str,
    pub tool: &'static str,
    pub hint: &'static str,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        invoke: "/task_list",
        tool: "task_list",
        hint: "列出任务",
    },
    SlashCommand {
        invoke: "/project_list",
        tool: "project_list",
        hint: "列出项目",
    },
    SlashCommand {
        invoke: "/tag_list",
        tool: "tag_list",
        hint: "列出标签",
    },
    SlashCommand {
        invoke: "/note_list",
        tool: "note_list",
        hint: "列出残留应用内笔记",
    },
    SlashCommand {
        invoke: "/schedule_list",
        tool: "schedule_list",
        hint: "列出定时任务",
    },
    SlashCommand {
        invoke: "/notification_list",
        tool: "notification_list",
        hint: "列出通知",
    },
    SlashCommand {
        invoke: "/ui_open",
        tool: "ui_open",
        hint: "打开视图，如 /ui_open today",
    },
    SlashCommand {
        invoke: "/search",
        tool: "search",
        hint: "检索任务与笔记",
    },
    SlashCommand {
        invoke: "/host_tool_list",
        tool: "host_tool_list",
        hint: "列出可用工具",
    },
    SlashCommand {
        invoke: "/get_goal",
        tool: "get_goal",
        hint: "查看当前目标",
    },
    SlashCommand {
        invoke: "/goal",
        tool: "get_goal",
        hint: "查看或创建会话目标",
    },
    SlashCommand {
        invoke: "/clear",
        tool: "clear",
        hint: "清空当前会话消息",
    },
    SlashCommand {
        invoke: "/rename",
        tool: "rename",
        hint: "重命名会话，如 /rename 今日复盘",
    },
    SlashCommand {
        invoke: "/retry",
        tool: "retry",
        hint: "重发上一条用户消息",
    },
    SlashCommand {
        invoke: "/compact",
        tool: "compact",
        hint: "把较早历史折叠成摘要，只保留最近几轮",
    },
    SlashCommand {
        invoke: "/worktree",
        tool: "worktree_open",
        hint: "为当前会话打开独立 git worktree",
    },
    SlashCommand {
        invoke: "/worktree_diff",
        tool: "worktree_diff",
        hint: "查看 worktree 里尚未提交的改动",
    },
];

/// Suggestions for a composer that currently looks like a slash command.
pub fn slash_suggestions(input: &str) -> Vec<&'static SlashCommand> {
    let line = input.lines().last().unwrap_or(input);
    let t = line.trim_start();
    if !t.starts_with('/') {
        return Vec::new();
    }
    let token = t.split_whitespace().next().unwrap_or(t);
    if t.len() > token.len() {
        return Vec::new();
    }
    let needle = token.to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .filter(|c| {
            c.invoke.starts_with(&needle) || c.invoke[1..].contains(needle.trim_start_matches('/'))
        })
        .collect()
}

/// Replace the last line's leading token with `invoke` plus a trailing space.
pub fn apply_slash_completion(input: &str, invoke: &str) -> String {
    match input.rfind('\n') {
        Some(i) => format!("{}{invoke} ", &input[..=i]),
        None => format!("{invoke} "),
    }
}

mod compact;
mod queue;
mod reply;

pub use compact::compact_thread_history;
pub use queue::{
    dequeue_user_text, enqueue_user_text, queued_user_texts, remove_queued_user_text,
    update_queued_user_text,
};
pub(in crate::turn) use reply::{builtin_reply, parse_slash_invocation};
pub(in crate::turn) fn retitle_default_thread(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    user_text: &str,
) {
    if thread.title != "新会话" && !thread.title.is_empty() {
        return;
    }
    let title: String = user_text
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(32)
        .collect();
    if title.is_empty() {
        return;
    }
    let Some(mut t) = repo
        .list_agent_threads()
        .into_iter()
        .find(|x| x.id == thread.id)
    else {
        return;
    };
    t.title = title;
    t.updated_at = now_ms();
    repo.upsert_agent_thread(t);
}
