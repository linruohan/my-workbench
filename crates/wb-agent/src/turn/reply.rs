//! 解析模型回复并驱动旧回合循环。

use super::model::{call_remote_model, history_to_openai};
use super::slash::builtin_reply;
use super::*;

/// Resolve the assistant text / tool calls without holding the repository lock.
pub async fn resolve_turn_reply(pending: &PendingTurn, proxy: Option<&str>) -> ModelReply {
    resolve_turn_reply_streaming(pending, proxy, |_| {}, None).await
}

/// Like [`resolve_turn_reply`], but invokes `on_event` with each content/tool fragment.
pub async fn resolve_turn_reply_streaming(
    pending: &PendingTurn,
    proxy: Option<&str>,
    mut on_event: impl FnMut(StreamEvent) + Send,
    cancel: Option<&AtomicBool>,
) -> ModelReply {
    if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
        return cancelled_reply();
    }
    if let Some(ref text) = pending.builtin_reply {
        if !text.is_empty() {
            on_event(StreamEvent::Text(text.clone()));
        }
        return ModelReply {
            content: text.clone(),
            ..ModelReply::default()
        };
    }
    call_remote_model(
        &pending.thread,
        &history_to_openai(&pending.history),
        proxy,
        true,
        &mut on_event,
        cancel,
    )
    .await
    .unwrap_or_else(model_error_reply)
}

pub async fn continue_turn_reply(cont: &ContinueTurn, proxy: Option<&str>) -> ModelReply {
    continue_turn_reply_streaming(cont, proxy, |_| {}, None).await
}

/// Like [`continue_turn_reply`], but invokes `on_event` with each content/tool fragment.
pub async fn continue_turn_reply_streaming(
    cont: &ContinueTurn,
    proxy: Option<&str>,
    mut on_event: impl FnMut(StreamEvent) + Send,
    cancel: Option<&AtomicBool>,
) -> ModelReply {
    if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
        return cancelled_reply();
    }
    call_remote_model(
        &cont.thread,
        &cont.messages,
        proxy,
        true,
        &mut on_event,
        cancel,
    )
    .await
    .unwrap_or_else(model_error_reply)
}

fn cancelled_reply() -> ModelReply {
    ModelReply::default()
}

fn model_error_reply(e: anyhow::Error) -> ModelReply {
    let msg = e.to_string();
    if msg.contains("已取消") {
        return cancelled_reply();
    }
    ModelReply {
        content: format!("模型请求失败：{msg}"),
        ..ModelReply::default()
    }
}

pub async fn run_user_turn(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    user_text: &str,
    proxy: Option<&str>,
) -> Result<TurnOutcome> {
    let pending = begin_user_turn(repo, thread, user_text);
    drive_pending_turn(repo, pending, proxy).await
}

/// Drive a turn when the latest user message is already on the thread (no duplicate insert).
pub async fn resume_thread_turn(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    proxy: Option<&str>,
) -> Result<TurnOutcome> {
    let history = repo.messages_for_thread(&thread.id);
    let user_text = history
        .iter()
        .rev()
        .find(|m| matches!(m.role, AgentRole::User))
        .map(|m| m.content.clone())
        .unwrap_or_default();
    let builtin_reply =
        if thread.model_ref == BUILTIN_MODEL_REF || thread.model_ref.starts_with("builtin:") {
            Some(builtin_reply(&user_text, repo))
        } else {
            None
        };
    let workspace_root = repo
        .list_agent_workspaces()
        .into_iter()
        .find(|w| w.id == thread.workspace_id)
        .and_then(|w| w.root_path);
    let pending = PendingTurn {
        thread: thread.clone(),
        user_text,
        history,
        builtin_reply,
        workspace_root,
    };
    drive_pending_turn(repo, pending, proxy).await
}

pub async fn drive_pending_turn(
    repo: &mut MemoryWorkbenchRepository,
    pending: PendingTurn,
    proxy: Option<&str>,
) -> Result<TurnOutcome> {
    let reply = resolve_turn_reply(&pending, proxy).await;
    let mut phase = finish_user_turn(repo, &pending, reply);
    loop {
        match phase {
            TurnPhase::Done(out) => return Ok(out),
            TurnPhase::Continue(cont, _) => {
                let reply = continue_turn_reply(cont.as_ref(), proxy).await;
                phase = finish_continue_turn(repo, cont.as_ref(), reply);
            }
        }
    }
}

/// Sync wrapper for nested subagent / background workers.
pub fn run_user_turn_blocking(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    user_text: &str,
    proxy: Option<&str>,
) -> Result<TurnOutcome> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(run_user_turn(repo, thread, user_text, proxy))
}

pub fn resume_thread_turn_blocking(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    proxy: Option<&str>,
) -> Result<TurnOutcome> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(resume_thread_turn(repo, thread, proxy))
}
