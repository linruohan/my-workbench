//! 宿主工具：界面、搜索、设置与本机扩展。

use super::super::super::{ToolEffect, ToolSpec};
use super::super::tool;

pub(super) fn settings_tools() -> Vec<ToolSpec> {
    vec![
        tool(
            "ui_open",
            ToolEffect::None,
            "打开界面视图（today/inbox/done/planner/timed/projects/knowledge/session/settings）",
            serde_json::json!({
                "view": { "type": "string" }
            }),
        ),
        tool(
            "search",
            ToolEffect::Read,
            "在任务、项目、标签中搜索。日常笔记走知识库；快照里残留的应用内笔记用 note_search",
            serde_json::json!({
                "query": { "type": "string" }
            }),
        ),
        tool(
            "settings_get",
            ToolEffect::Read,
            "读取安全设置项（themeMode/systemNotifications/httpProxy/defaultModelRef/personality/skillsDirs/pluginsDirs）",
            serde_json::json!({
                "key": { "type": "string" }
            }),
        ),
        tool(
            "settings_set",
            ToolEffect::Write,
            "写入安全设置项（同上 key 白名单）",
            serde_json::json!({
                "key": { "type": "string" },
                "value": {}
            }),
        ),
        tool(
            "host_tool_list",
            ToolEffect::Read,
            "列出已注册的 Agent 工具名与效果",
            serde_json::json!({}),
        ),
        tool(
            "host_tool_run",
            ToolEffect::Write,
            "运行设置里已安装且已启用的本机工具。未安装、获取失败或已关闭的不能调用",
            serde_json::json!({
                "toolId": { "type": "string" },
                "args": { "type": "string" },
                "cwd": { "type": "string" }
            }),
        ),
        tool(
            "skill_list",
            ToolEffect::Read,
            "列出已启用的技能",
            serde_json::json!({}),
        ),
        tool(
            "skill_load",
            ToolEffect::Read,
            "加载已启用技能的全文",
            serde_json::json!({
                "name": { "type": "string" }
            }),
        ),
        tool(
            "plugin_list",
            ToolEffect::Read,
            "列出插件目录",
            serde_json::json!({}),
        ),
        tool(
            "mcp_list",
            ToolEffect::Read,
            "列出已配置的 MCP 服务器",
            serde_json::json!({}),
        ),
        tool(
            "mcp_add",
            ToolEffect::Write,
            "添加 MCP 服务器配置（仅 prefs，无协议运行时）",
            serde_json::json!({
                "name": { "type": "string" },
                "command": { "type": "string" },
                "args": { "type": "array" },
                "url": { "type": "string" }
            }),
        ),
        tool(
            "mcp_remove",
            ToolEffect::Write,
            "按序号或名称删除 MCP 配置",
            serde_json::json!({
                "index": { "type": "integer" },
                "name": { "type": "string" }
            }),
        ),
        tool(
            "mcp_call",
            ToolEffect::Write,
            "连接已配置的 stdio MCP：不传 tool 时列出工具，否则调用",
            serde_json::json!({
                "name": { "type": "string" },
                "tool": { "type": "string" },
                "arguments": { "type": "object" }
            }),
        ),
    ]
}
