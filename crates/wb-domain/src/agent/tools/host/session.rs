//! 宿主工具：旧会话、目标、记忆与待办。

use super::super::super::{ToolEffect, ToolSpec};
use super::super::tool;

pub(super) fn session_tools() -> Vec<ToolSpec> {
    vec![
        tool(
            "session_search",
            ToolEffect::Read,
            "在 Agent 会话消息中搜索",
            serde_json::json!({
                "query": { "type": "string" },
                "threadId": { "type": "string" }
            }),
        ),
        tool(
            "session_trace",
            ToolEffect::Read,
            "摘要指定/最近会话的近期消息",
            serde_json::json!({
                "threadId": { "type": "string" },
                "limit": { "type": "integer" }
            }),
        ),
        tool(
            "session_event_search",
            ToolEffect::Read,
            "单会话消息事件搜索（1-based seq）；beforeLastUser 默认 true",
            serde_json::json!({
                "query": { "type": "string" },
                "threadId": { "type": "string" },
                "beforeLastUser": { "type": "boolean" }
            }),
        ),
        tool(
            "session_event_read",
            ToolEffect::Read,
            "按 1-based seq 读取消息，可选前后邻居",
            serde_json::json!({
                "seq": { "type": "integer" },
                "threadId": { "type": "string" },
                "neighbors": { "type": "integer" }
            }),
        ),
        tool(
            "session_event_trace",
            ToolEffect::Read,
            "围绕 seq 的邻居与同 toolCallId 关联",
            serde_json::json!({
                "seq": { "type": "integer" },
                "threadId": { "type": "string" },
                "window": { "type": "integer" }
            }),
        ),
        tool(
            "get_goal",
            ToolEffect::Read,
            "查看当前会话 goal",
            serde_json::json!({}),
        ),
        tool(
            "create_goal",
            ToolEffect::Write,
            "旧 Agent 线程只读，不再创建 goal",
            serde_json::json!({
                "objective": { "type": "string" },
                "maxRounds": { "type": "integer" }
            }),
        ),
        tool(
            "update_goal",
            ToolEffect::Write,
            "旧 Agent 线程只读，不再更新 goal",
            serde_json::json!({
                "action": { "type": "string" },
                "objective": { "type": "string" }
            }),
        ),
        tool(
            "memory_list",
            ToolEffect::Read,
            "列出 Agent 记忆短事实",
            serde_json::json!({}),
        ),
        tool(
            "memory_add",
            ToolEffect::Write,
            "添加一条 Agent 记忆",
            serde_json::json!({
                "text": { "type": "string" }
            }),
        ),
        tool(
            "memory_save",
            ToolEffect::Write,
            "同 memory_add",
            serde_json::json!({
                "text": { "type": "string" }
            }),
        ),
        tool(
            "memory_remove",
            ToolEffect::Write,
            "按序号或全文删除一条记忆（index 从 1 起）",
            serde_json::json!({
                "index": { "type": "integer" },
                "text": { "type": "string" }
            }),
        ),
        tool(
            "memory_forget",
            ToolEffect::Write,
            "同 memory_remove",
            serde_json::json!({
                "index": { "type": "integer" },
                "text": { "type": "string" }
            }),
        ),
        tool(
            "hook_list",
            ToolEffect::Read,
            "列出已启用的钩子",
            serde_json::json!({}),
        ),
        tool(
            "session_set_model",
            ToolEffect::Write,
            "旧 Agent 线程只读，不再切换模型",
            serde_json::json!({
                "modelRef": { "type": "string" },
                "threadId": { "type": "string" }
            }),
        ),
        tool(
            "subagent_list",
            ToolEffect::Read,
            "列出 prefs 中登记的子智能体定义",
            serde_json::json!({}),
        ),
        tool(
            "subagent",
            ToolEffect::Write,
            "在当前工作区新开 Hadron 会话跑子智能体；wait=true 等到回复，否则立即返回会话 id",
            serde_json::json!({
                "name": { "type": "string" },
                "task": { "type": "string" },
                "wait": { "type": "boolean" }
            }),
        ),
        tool(
            "list_agents",
            ToolEffect::Read,
            "列出主聊天里的子智能体会话；带旧 threadId 时仍读旧注册表",
            serde_json::json!({
                "scope": { "type": "string" },
                "threadId": { "type": "string" }
            }),
        ),
        tool(
            "send_message",
            ToolEffect::Write,
            "向子智能体 Hadron 会话投递消息",
            serde_json::json!({
                "agent_id": { "type": "string" },
                "message": { "type": "string" },
                "threadId": { "type": "string" }
            }),
        ),
        tool(
            "interrupt_agent",
            ToolEffect::Write,
            "中断子智能体 Hadron 会话的当前轮次",
            serde_json::json!({
                "agent_id": { "type": "string" },
                "threadId": { "type": "string" }
            }),
        ),
        tool(
            "todo_write",
            ToolEffect::Write,
            "旧 Agent 线程只读，不再写入会话待办",
            serde_json::json!({
                "todos": { "type": "array" },
                "merge": { "type": "boolean" }
            }),
        ),
        tool(
            "todo_list",
            ToolEffect::Read,
            "列出 Agent 会话待办",
            serde_json::json!({}),
        ),
        tool(
            "ask_user_question",
            ToolEffect::None,
            "向用户提问并等待回复",
            serde_json::json!({
                "question": { "type": "string" }
            }),
        ),
    ]
}
