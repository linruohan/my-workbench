//! 宿主工具：任务、项目、标签与计时。

use super::super::super::{ToolEffect, ToolSpec};
use super::super::tool;

pub(super) fn task_tools() -> Vec<ToolSpec> {
    vec![
        tool(
            "task_list",
            ToolEffect::Read,
            "列出任务",
            serde_json::json!({
                "projectId": { "type": "string" },
                "query": { "type": "string" }
            }),
        ),
        tool(
            "task_create",
            ToolEffect::Write,
            "创建任务。title 可含今天/明天/时刻、截止、提前N分钟和 #项目",
            serde_json::json!({
                "title": { "type": "string" },
                "projectId": { "type": "string" }
            }),
        ),
        tool(
            "task_complete",
            ToolEffect::Write,
            "完成任务",
            serde_json::json!({
                "taskId": { "type": "string" }
            }),
        ),
        tool(
            "task_incomplete",
            ToolEffect::Write,
            "取消完成任务",
            serde_json::json!({
                "taskId": { "type": "string" }
            }),
        ),
        tool(
            "task_reopen",
            ToolEffect::Write,
            "重新打开任务（同 task_incomplete）",
            serde_json::json!({
                "taskId": { "type": "string" },
                "title": { "type": "string" }
            }),
        ),
        tool(
            "task_get",
            ToolEffect::Read,
            "查看单个任务（含子任务）",
            serde_json::json!({
                "taskId": { "type": "string" },
                "title": { "type": "string" }
            }),
        ),
        tool(
            "task_list_today",
            ToolEffect::Read,
            "列出今日任务",
            serde_json::json!({}),
        ),
        tool(
            "task_update",
            ToolEffect::Write,
            "修改任务标题、备注、项目或预估",
            serde_json::json!({
                "taskId": { "type": "string" },
                "title": { "type": "string" },
                "notes": { "type": "string" },
                "projectId": { "type": "string" },
                "timeEstimateMinutes": { "type": "number" }
            }),
        ),
        tool(
            "task_schedule",
            ToolEffect::Write,
            "设置计划日或计划时刻",
            serde_json::json!({
                "taskId": { "type": "string" },
                "dueDay": { "type": "string" },
                "dueWithTime": { "type": "integer" },
                "remindOption": { "type": "string" }
            }),
        ),
        tool(
            "task_set_deadline",
            ToolEffect::Write,
            "设置截止日期或时刻",
            serde_json::json!({
                "taskId": { "type": "string" },
                "deadlineDay": { "type": "string" },
                "deadlineWithTime": { "type": "integer" },
                "remindOption": { "type": "string" }
            }),
        ),
        tool(
            "task_set_reminder",
            ToolEffect::Write,
            "设置提醒：remindAt、deadlineRemindAt 或 remindOption；target 为 deadline 时改截止提醒",
            serde_json::json!({
                "taskId": { "type": "string" },
                "remindOption": { "type": "string" },
                "remindAt": { "type": "integer" },
                "deadlineRemindAt": { "type": "integer" },
                "target": { "type": "string" }
            }),
        ),
        tool(
            "task_move_backlog",
            ToolEffect::Write,
            "清除计划，移入待办",
            serde_json::json!({
                "taskId": { "type": "string" }
            }),
        ),
        tool(
            "task_add_subtask",
            ToolEffect::Write,
            "为任务添加子任务",
            serde_json::json!({
                "parentId": { "type": "string" },
                "title": { "type": "string" }
            }),
        ),
        tool(
            "task_delete",
            ToolEffect::Write,
            "删除任务及其子任务",
            serde_json::json!({
                "taskId": { "type": "string" }
            }),
        ),
        tool(
            "project_list",
            ToolEffect::Read,
            "列出项目",
            serde_json::json!({}),
        ),
        tool(
            "project_create",
            ToolEffect::Write,
            "创建项目",
            serde_json::json!({
                "title": { "type": "string" }
            }),
        ),
        tool(
            "project_archive",
            ToolEffect::Write,
            "归档或取消归档项目",
            serde_json::json!({
                "projectId": { "type": "string" },
                "title": { "type": "string" },
                "archived": { "type": "boolean" }
            }),
        ),
        tool(
            "tag_list",
            ToolEffect::Read,
            "列出标签",
            serde_json::json!({}),
        ),
        tool(
            "tag_create",
            ToolEffect::Write,
            "创建标签",
            serde_json::json!({
                "title": { "type": "string" }
            }),
        ),
        tool(
            "tag_add",
            ToolEffect::Write,
            "给任务添加标签",
            serde_json::json!({
                "taskId": { "type": "string" },
                "tagId": { "type": "string" }
            }),
        ),
        tool(
            "tag_assign",
            ToolEffect::Write,
            "按标签名或 id 给任务打标，不存在则创建",
            serde_json::json!({
                "taskId": { "type": "string" },
                "tagId": { "type": "string" },
                "tagTitle": { "type": "string" }
            }),
        ),
        tool(
            "timer_start",
            ToolEffect::Write,
            "开始为任务计时，与界面跑表共用同一份状态（有子任务的父任务不可计时）",
            serde_json::json!({
                "taskId": { "type": "string" }
            }),
        ),
        tool(
            "timer_stop",
            ToolEffect::Write,
            "停止当前计时并记入当日用时；界面上正在跑的表也会停",
            serde_json::json!({}),
        ),
        tool(
            "timer_status",
            ToolEffect::Read,
            "查看任务累计计时",
            serde_json::json!({
                "taskId": { "type": "string" }
            }),
        ),
        tool(
            "timer_add",
            ToolEffect::Write,
            "为任务记入一段用时（毫秒或分钟）",
            serde_json::json!({
                "taskId": { "type": "string" },
                "elapsedMs": { "type": "integer" },
                "minutes": { "type": "integer" }
            }),
        ),
    ]
}
