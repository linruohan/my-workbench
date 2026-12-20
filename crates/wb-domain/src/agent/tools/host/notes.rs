//! 宿主工具：残留应用内笔记。

use super::super::super::{ToolEffect, ToolSpec};
use super::super::tool;

pub(super) fn note_tools() -> Vec<ToolSpec> {
    vec![
        tool(
            "note_list",
            ToolEffect::Read,
            "列出快照里残留的应用内笔记；日常笔记请用知识库 Markdown",
            serde_json::json!({}),
        ),
        tool(
            "note_create",
            ToolEffect::Write,
            "在快照里创建一条残留应用内笔记；日常笔记请写知识库 Markdown",
            serde_json::json!({
                "title": { "type": "string" },
                "body": { "type": "string" }
            }),
        ),
        tool(
            "note_get",
            ToolEffect::Read,
            "读取一条快照里残留的应用内笔记",
            serde_json::json!({
                "noteId": { "type": "string" },
                "title": { "type": "string" }
            }),
        ),
        tool(
            "note_search",
            ToolEffect::Read,
            "按标题或正文搜索快照里残留的应用内笔记",
            serde_json::json!({
                "query": { "type": "string" }
            }),
        ),
        tool(
            "note_update",
            ToolEffect::Write,
            "更新快照里残留应用内笔记的标题或正文",
            serde_json::json!({
                "noteId": { "type": "string" },
                "title": { "type": "string" },
                "body": { "type": "string" }
            }),
        ),
        tool(
            "note_delete",
            ToolEffect::Write,
            "删除快照里残留的应用内笔记",
            serde_json::json!({
                "noteId": { "type": "string" }
            }),
        ),
    ]
}
