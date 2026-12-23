use crate::fs_observe::{observe_path, require_observed_for_existing};
use crate::managed_agents::list_managed_agents;
use crate::session_goal::get_goal;
use crate::session_todo::list_todos;
use anyhow::Result;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use wb_domain::{
    AgentMessage, AgentPermissionMode, NotificationKind, PatchAction, ReminderOptionId,
    SchedulePatch, Task, TimedIntervalUnit, TimedSchedulePreset, ToolEffect, ToolGate, ToolSpec,
    apply_hunks, apply_schedule_patch, at_local_time, builtin_host_tools, clear_plan_fields,
    create_task_draft, create_timed_task_draft, format_local_day, gate_tool, is_today_member,
    make_custom_schedule, make_preset_schedule, parse_apply_patch, parse_quick_capture,
    settle_timer_segment, shift_remind_at, workspace_tools,
};
use wb_host::{
    active_skills, cleanup_tool_spill, ensure_session_worktree, git_snapshot, global_jobs,
    global_terminals, list_files_recursive, list_plugins, list_skills, load_skill,
    managed_tool_block_reason, managed_tool_location, managed_tools_brief, maybe_spill,
    mcp_http_call, mcp_stdio_call, ocr_image, ocr_status, path_is_within, paths_equal,
    present_path, probe_workspace_dependencies, read_image_info, read_text, resolve_agent_cwd,
    run_shell_in, run_shell_kind, set_agent_cwd, shell_command_block_reason, web_fetch, web_search,
    which_bin, write_text,
};
use wb_store::now_ms;
use wb_store::{MemoryWorkbenchRepository, load_prefs, update_prefs};

#[derive(Debug, Clone, Default)]
pub struct ToolResult {
    pub ok: bool,
    pub content: String,
    /// When set, the app should navigate to this view id (e.g. `today`).
    pub open_view: Option<String>,
}

impl ToolResult {
    pub fn ok_text(content: impl Into<String>) -> Self {
        Self {
            ok: true,
            content: content.into(),
            open_view: None,
        }
    }

    pub fn err_text(content: impl Into<String>) -> Self {
        Self {
            ok: false,
            content: content.into(),
            open_view: None,
        }
    }
}

mod helpers;
mod notes;
mod schedule;
mod session;
mod settings;
mod tasks;
mod workspace;

pub(in crate::execute) use helpers::*;
pub use helpers::{all_tools, check_gate, find_tool};

fn sync_host_runtime_from_disk() {
    let prefs = load_prefs().unwrap_or_default();
    wb_host::set_host_runtime_prefs(wb_host::HostRuntimePrefs {
        http_proxy: prefs.http_proxy,
        voice_engine: prefs.voice.engine,
        voice_language: prefs.voice.language,
        voice_input_device: prefs.voice.input_device,
    });
}

pub fn execute_tool(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    sync_host_runtime_from_disk();
    bind_persisted_cwd(repo, args);
    if tasks::handles(name) {
        return tasks::dispatch(repo, name, args, workspace_root);
    }
    if notes::handles(name) {
        return notes::dispatch(repo, name, args, workspace_root);
    }
    if schedule::handles(name) {
        return schedule::dispatch(repo, name, args, workspace_root);
    }
    if session::handles(name) {
        return session::dispatch(repo, name, args, workspace_root);
    }
    if settings::handles(name) {
        return settings::dispatch(repo, name, args, workspace_root);
    }
    if workspace::handles(name) {
        return workspace::dispatch(repo, name, args, workspace_root);
    }
    Ok(ToolResult::err_text(format!("未知工具: {name}")))
}

#[cfg(test)]
mod tests;
