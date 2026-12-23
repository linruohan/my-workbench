#![allow(dead_code, unused_imports)]

use crate::execute::{ToolResult, all_tools, check_gate, execute_tool};
use crate::providers::{load_credentials, load_providers};
use anyhow::Result;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;
use wb_domain::{
    AgentApproval, AgentEvent, AgentMessage, AgentPermissionMode, AgentRole, AgentThread,
    ApprovalStatus, BUILTIN_MODEL_REF, PlannedCall, ToolGate, command_allow_key, create_id,
};
use wb_host::{active_skills, chat_completions_stream};
use wb_store::MemoryWorkbenchRepository;
use wb_store::now_ms;

const MAX_TOOL_ROUNDS: usize = 4;

#[derive(Debug, Clone)]
pub struct TurnOutcome {
    pub assistant: AgentMessage,
    pub tool_messages: Vec<AgentMessage>,
    pub open_view: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModelReply {
    pub content: String,
    pub tool_calls: Vec<PlannedCall>,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
}

/// Incremental model output for the live draft card.
#[derive(Debug, Clone)]
pub enum StreamEvent {
    Text(String),
    Tool { name: String },
    Stage { label: String },
}

/// Prepared turn state that can leave the repo lock before awaiting the model.
#[derive(Debug, Clone)]
pub struct PendingTurn {
    pub thread: AgentThread,
    pub user_text: String,
    pub history: Vec<AgentMessage>,
    pub builtin_reply: Option<String>,
    pub workspace_root: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ContinueTurn {
    pub thread: AgentThread,
    pub workspace_root: Option<String>,
    pub messages: Vec<Value>,
    pub round: usize,
}

/// Insert the user message and collect everything needed for the model call.
pub fn begin_user_turn(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    user_text: &str,
) -> PendingTurn {
    let now = now_ms();
    let user_msg = AgentMessage {
        id: create_id(now),
        thread_id: thread.id.clone(),
        role: AgentRole::User,
        content: user_text.to_string(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        duration_ms: None,
        created_at: now,
    };
    repo.upsert_agent_message(user_msg);
    retitle_default_thread(repo, thread, user_text);

    let history = repo.messages_for_thread(&thread.id);
    let builtin_reply =
        if thread.model_ref == BUILTIN_MODEL_REF || thread.model_ref.starts_with("builtin:") {
            Some(builtin_reply(user_text, repo))
        } else {
            None
        };
    let workspace_root = repo
        .list_agent_workspaces()
        .into_iter()
        .find(|w| w.id == thread.workspace_id)
        .and_then(|w| w.root_path);

    PendingTurn {
        thread: thread.clone(),
        user_text: user_text.to_string(),
        history,
        builtin_reply,
        workspace_root,
    }
}

#[derive(Debug)]
pub enum TurnPhase {
    Done(TurnOutcome),
    Continue(Box<ContinueTurn>, TurnOutcome),
}

impl TurnPhase {
    pub fn open_view(&self) -> Option<&str> {
        match self {
            Self::Done(out) | Self::Continue(_, out) => out.open_view.as_deref(),
        }
    }
}

mod apply;
mod approval;
mod tools;

pub use apply::{
    finish_continue_turn, finish_continue_turn_with_stage, finish_user_turn,
    finish_user_turn_with_stage,
};
pub use approval::{
    cycle_permission_mode, pending_approvals_for_thread, permission_mode_label, resolve_approval,
};
#[cfg(test)]
pub(in crate::turn) use tools::create_approval_with_call;
mod model;
mod reply;
mod slash;

use model::*;
pub use slash::*;
use slash::{builtin_reply, retitle_default_thread};

pub fn create_thread(workspace_id: &str, title: &str, model_ref: Option<&str>) -> AgentThread {
    let now = now_ms();
    AgentThread {
        id: create_id(now),
        workspace_id: workspace_id.into(),
        project_id: None,
        title: title.into(),
        model_ref: model_ref.unwrap_or(BUILTIN_MODEL_REF).into(),
        permission_mode: AgentPermissionMode::Ask,
        queue_json: None,
        web_url: None,
        archived_at: None,
        pinned_at: None,
        session_todos: Vec::new(),
        session_goal: None,
        cwd: None,
        draft: None,
        allowed_commands: Vec::new(),
        created_at: now,
        updated_at: now,
    }
}

#[cfg(test)]
mod tests;
pub use reply::*;
