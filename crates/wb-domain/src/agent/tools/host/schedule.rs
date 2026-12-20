//! 宿主工具：通知与定时任务。

use super::super::super::{ToolEffect, ToolSpec};
use super::super::tool;

pub(super) fn schedule_tools() -> Vec<ToolSpec> {
    vec![
        tool(
            "notification_list",
            ToolEffect::Read,
            "列出通知",
            serde_json::json!({}),
        ),
        tool(
            "notification_dismiss",
            ToolEffect::Write,
            "关闭一条通知",
            serde_json::json!({
                "notificationId": { "type": "string" }
            }),
        ),
        tool(
            "notification_snooze",
            ToolEffect::Write,
            "稍后提醒一条通知",
            serde_json::json!({
                "notificationId": { "type": "string" },
                "minutes": { "type": "integer" }
            }),
        ),
        tool(
            "notification_create",
            ToolEffect::Write,
            "创建一条通知（写入通知中心）",
            serde_json::json!({
                "title": { "type": "string" },
                "body": { "type": "string" },
                "kind": { "type": "string" }
            }),
        ),
        tool(
            "schedule_list",
            ToolEffect::Read,
            "列出定时任务",
            serde_json::json!({}),
        ),
        tool(
            "schedule_view",
            ToolEffect::Read,
            "查看单个定时任务详情",
            serde_json::json!({
                "scheduleId": { "type": "string" }
            }),
        ),
        tool(
            "schedule_create",
            ToolEffect::Write,
            "创建定时任务（preset: hourly/daily/weekdays/weekly/monthly，或 every+unit）",
            serde_json::json!({
                "title": { "type": "string" },
                "command": { "type": "string" },
                "preset": { "type": "string" },
                "atTime": { "type": "string" },
                "every": { "type": "integer" },
                "unit": { "type": "string" }
            }),
        ),
        tool(
            "schedule_edit",
            ToolEffect::Write,
            "编辑定时任务标题/命令；action=delete 时删除",
            serde_json::json!({
                "scheduleId": { "type": "string" },
                "action": { "type": "string" },
                "title": { "type": "string" },
                "command": { "type": "string" },
                "enabled": { "type": "boolean" }
            }),
        ),
        tool(
            "schedule_enable",
            ToolEffect::Write,
            "启用或停用定时任务",
            serde_json::json!({
                "scheduleId": { "type": "string" },
                "enabled": { "type": "boolean" }
            }),
        ),
        tool(
            "schedule_delete",
            ToolEffect::Destructive,
            "删除定时任务",
            serde_json::json!({
                "scheduleId": { "type": "string" }
            }),
        ),
    ]
}
