//! 把模型回复落成消息、审批与工具结果。

use super::slash::parse_slash_invocation;
use super::*;

/// Apply slash tools + model reply under the repository lock.
pub fn finish_user_turn(
    repo: &mut MemoryWorkbenchRepository,
    pending: &PendingTurn,
    reply: ModelReply,
) -> TurnPhase {
    finish_user_turn_with_stage(repo, pending, reply, |_| {})
}

/// Like [`finish_user_turn`], but reports tool-loop stage labels via `on_stage`.
pub fn finish_user_turn_with_stage(
    repo: &mut MemoryWorkbenchRepository,
    pending: &PendingTurn,
    reply: ModelReply,
    mut on_stage: impl FnMut(&str),
) -> TurnPhase {
    let mut tool_messages = Vec::new();
    let mut open_view = None;
    let mut openai_messages = history_to_openai(&pending.history);

    // Auto-title on first user message.
    if pending.thread.title == "新会话" {
        let trimmed = pending.user_text.trim();
        if !trimmed.is_empty() {
            let mut thread = pending.thread.clone();
            let mut title: String = trimmed.chars().take(24).collect();
            if trimmed.chars().count() > 24 {
                title.push('…');
            }
            thread.title = title;
            thread.updated_at = now_ms();
            repo.upsert_agent_thread(thread);
        }
    }

    if let Some((tool_name, args)) = parse_slash_invocation(&pending.user_text) {
        on_stage(&format!("执行 /{tool_name}…"));
        let (msgs, view, _) = super::tools::dispatch_tool_calls(
            repo,
            &pending.thread,
            &[PlannedCall {
                id: format!("slash-{}", create_id(now_ms())),
                name: tool_name.into(),
                args,
            }],
            pending.workspace_root.as_deref(),
        );
        tool_messages.extend(msgs);
        if view.is_some() {
            open_view = view;
        }
    }

    let thread = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == pending.thread.id)
        .unwrap_or_else(|| pending.thread.clone());

    apply_model_reply_inner(
        repo,
        &thread,
        pending.workspace_root.clone(),
        reply,
        &mut openai_messages,
        &mut tool_messages,
        &mut open_view,
        0,
        &mut on_stage,
    )
}

pub fn finish_continue_turn(
    repo: &mut MemoryWorkbenchRepository,
    cont: &ContinueTurn,
    reply: ModelReply,
) -> TurnPhase {
    finish_continue_turn_with_stage(repo, cont, reply, |_| {})
}

/// Like [`finish_continue_turn`], but reports tool-loop stage labels via `on_stage`.
pub fn finish_continue_turn_with_stage(
    repo: &mut MemoryWorkbenchRepository,
    cont: &ContinueTurn,
    reply: ModelReply,
    mut on_stage: impl FnMut(&str),
) -> TurnPhase {
    let mut tool_messages = Vec::new();
    let mut open_view = None;
    let mut openai_messages = cont.messages.clone();
    apply_model_reply_inner(
        repo,
        &cont.thread,
        cont.workspace_root.clone(),
        reply,
        &mut openai_messages,
        &mut tool_messages,
        &mut open_view,
        cont.round,
        &mut on_stage,
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::turn) fn apply_model_reply_inner(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    workspace_root: Option<String>,
    reply: ModelReply,
    openai_messages: &mut Vec<Value>,
    tool_messages: &mut Vec<AgentMessage>,
    open_view: &mut Option<String>,
    round: usize,
    on_stage: &mut impl FnMut(&str),
) -> TurnPhase {
    let tool_calls_json = if reply.tool_calls.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&reply.tool_calls).unwrap_or_default())
    };

    let assistant = AgentMessage {
        id: create_id(now_ms()),
        thread_id: thread.id.clone(),
        role: AgentRole::Assistant,
        content: if reply.content.is_empty() && !reply.tool_calls.is_empty() {
            format!("调用工具：{}", super::tools::tool_names(&reply.tool_calls))
        } else {
            reply.content.clone()
        },
        tool_name: None,
        tool_call_id: None,
        tool_calls_json,
        duration_ms: None,
        created_at: now_ms(),
    };
    repo.upsert_agent_message(assistant.clone());
    if reply.prompt_tokens.is_some() || reply.completion_tokens.is_some() {
        let prompt = reply.prompt_tokens.unwrap_or(0);
        let completion = reply.completion_tokens.unwrap_or(0);
        super::tools::ledger(
            repo,
            &thread.id,
            "model_usage",
            &thread.model_ref,
            &format!("输入 {prompt} · 输出 {completion}"),
            Some(true),
            None,
        );
    }

    openai_messages.push(assistant_openai_message(&reply));

    let mut asked = false;
    if !reply.tool_calls.is_empty() {
        let round_label = format!("工具轮 {}/{}", round + 1, MAX_TOOL_ROUNDS);
        on_stage(&round_label);
        let names = super::tools::tool_names(&reply.tool_calls);
        if !names.is_empty() {
            on_stage(&format!("{round_label} · {names}"));
        }
        let (msgs, view, had_ask) = super::tools::dispatch_tool_calls(
            repo,
            thread,
            &reply.tool_calls,
            workspace_root.as_deref(),
        );
        if view.is_some() {
            *open_view = view;
        }
        asked = had_ask;
        for m in &msgs {
            openai_messages.push(json!({
                "role": "tool",
                "tool_call_id": m.tool_call_id.clone().unwrap_or_default(),
                "content": m.content.clone(),
            }));
        }
        tool_messages.extend(msgs);
        if asked {
            on_stage(&format!("{round_label} · 等待审批"));
        } else if !reply.tool_calls.is_empty() {
            on_stage(&format!("{round_label} · 已执行，整理回复…"));
        }
    }

    for m in tool_messages.iter() {
        repo.upsert_agent_message(m.clone());
    }

    let mut thread = thread.clone();
    thread.updated_at = now_ms();
    repo.upsert_agent_thread(thread.clone());

    let outcome = TurnOutcome {
        assistant: assistant.clone(),
        tool_messages: tool_messages.clone(),
        open_view: open_view.clone(),
    };

    let can_continue = !asked
        && !reply.tool_calls.is_empty()
        && round + 1 < MAX_TOOL_ROUNDS
        && !thread.model_ref.starts_with("builtin:");

    if can_continue {
        TurnPhase::Continue(
            Box::new(ContinueTurn {
                thread,
                workspace_root,
                messages: openai_messages.clone(),
                round: round + 1,
            }),
            outcome,
        )
    } else {
        TurnPhase::Done(outcome)
    }
}
