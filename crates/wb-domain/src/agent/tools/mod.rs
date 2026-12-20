//! 工作台宿主工具与工作区工具目录。

use super::{ToolEffect, ToolSpec};

mod host;
mod workspace;

pub use host::builtin_host_tools;
pub use workspace::workspace_tools;

pub(in crate::agent) fn tool(
    name: &str,
    effect: ToolEffect,
    description: &str,
    properties: serde_json::Value,
) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        effect,
        description: description.into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": properties,
            "additionalProperties": false
        }),
    }
}
