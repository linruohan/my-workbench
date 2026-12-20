//! `tasks` 工具族。

use super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "task_list"
            | "task_create"
            | "task_complete"
            | "task_incomplete"
            | "task_reopen"
            | "task_get"
            | "task_list_today"
            | "task_update"
            | "task_schedule"
            | "task_set_deadline"
            | "task_set_reminder"
            | "task_move_backlog"
            | "task_add_subtask"
            | "task_delete"
            | "project_list"
            | "project_create"
            | "project_archive"
            | "tag_list"
            | "tag_create"
            | "tag_add"
            | "tag_assign"
            | "timer_start"
            | "timer_stop"
            | "timer_status"
            | "timer_add"
    )
}

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    _workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "task_list" | "task_create" | "task_complete" | "task_incomplete" | "task_reopen"
        | "task_get" | "task_list_today" | "task_update" | "task_schedule"
        | "task_set_deadline" | "task_set_reminder" | "task_move_backlog" | "task_add_subtask"
        | "task_delete" => items::dispatch(repo, name, args),
        "project_list" | "project_create" | "project_archive" | "tag_list" | "tag_create"
        | "tag_add" | "tag_assign" | "timer_start" | "timer_stop" | "timer_status"
        | "timer_add" => catalog::dispatch(repo, name, args),
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}

mod catalog;
mod items;
