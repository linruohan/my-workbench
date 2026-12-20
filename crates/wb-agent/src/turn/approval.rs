//! 工具审批、权限阶梯与待审批查询。

use super::tools::{current_tool_round, ledger, tool_msg, with_thread_id};
use super::*;

pub fn resolve_approval(
    repo: &mut MemoryWorkbenchRepository,
    approval_id: &str,
    approved: bool,
    workspace_root: Option<&str>,
) -> Result<TurnPhase> {
    let Some(mut approval) = repo
        .list_agent_approvals()
        .into_iter()
        .find(|a| a.id == approval_id)
    else {
        anyhow::bail!("审批不存在");
    };
    if !matches!(approval.status, ApprovalStatus::Pending) {
        anyhow::bail!("审批已处理");
    }
    let now = now_ms();
    approval.status = if approved {
        ApprovalStatus::Approved
    } else {
        ApprovalStatus::Denied
    };
    approval.resolved_at = Some(now);
    repo.upsert_agent_approval(approval.clone());
    if approved {
        if let Ok(args) = serde_json::from_str::<Value>(&approval.args_json) {
            if let Some(key) = command_allow_key(&approval.tool_name, &args) {
                if let Some(thread) = repo.get_agent_thread(&approval.thread_id).cloned() {
                    if thread.permission_mode == AgentPermissionMode::Auto
                        && !thread.allowed_commands.iter().any(|item| item == &key)
                    {
                        let mut thread = thread;
                        thread.allowed_commands.push(key);
                        repo.upsert_agent_thread(thread);
                    }
                }
            }
        }
    }
    ledger(
        repo,
        &approval.thread_id,
        if approved {
            "approval_granted"
        } else {
            "approval_denied"
        },
        &approval.tool_name,
        &approval.summary,
        Some(approved),
        None,
    );

    let mut open_view = None;
    let content =
        if approved {
            let mut args: Value =
                serde_json::from_str(&approval.args_json).unwrap_or_else(|_| json!({}));
            args = with_thread_id(&args, &approval.thread_id);
            let result = execute_tool(repo, &approval.tool_name, &args, workspace_root)
                .unwrap_or_else(|e| ToolResult {
                    ok: false,
                    content: e.to_string(),
                    open_view: None,
                });
            open_view = result.open_view.clone();
            format!("已批准并执行 {}：{}", approval.tool_name, result.content)
        } else {
            format!("已拒绝 {}", approval.tool_name)
        };

    let msg = tool_msg(
        &approval.thread_id,
        &approval.tool_name,
        approval.tool_call_id.as_deref(),
        &content,
    );
    repo.upsert_agent_message(msg.clone());

    let outcome = TurnOutcome {
        assistant: msg.clone(),
        tool_messages: vec![msg],
        open_view,
    };

    finish_after_user_input(repo, &approval, outcome, workspace_root)
}

/// Wait for the remaining pending inputs, or build the next model round.
pub(in crate::turn) fn finish_after_user_input(
    repo: &mut MemoryWorkbenchRepository,
    approval: &AgentApproval,
    outcome: TurnOutcome,
    workspace_root: Option<&str>,
) -> Result<TurnPhase> {
    let thread = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == approval.thread_id)
        .ok_or_else(|| anyhow::anyhow!("找不到会话"))?;

    // If more approvals/questions are still pending, stop and wait.
    if !pending_approvals_for_thread(repo, &approval.thread_id).is_empty() {
        return Ok(TurnPhase::Done(outcome));
    }

    let round = current_tool_round(&repo.messages_for_thread(&approval.thread_id));
    let can_continue = round < MAX_TOOL_ROUNDS && !thread.model_ref.starts_with("builtin:");
    if can_continue {
        let messages = history_to_openai(&repo.messages_for_thread(&approval.thread_id));
        Ok(TurnPhase::Continue(
            Box::new(ContinueTurn {
                thread,
                workspace_root: workspace_root.map(|s| s.to_string()),
                messages,
                round,
            }),
            outcome,
        ))
    } else {
        Ok(TurnPhase::Done(outcome))
    }
}

pub fn pending_approvals_for_thread(
    repo: &MemoryWorkbenchRepository,
    thread_id: &str,
) -> Vec<AgentApproval> {
    repo.list_agent_approvals()
        .into_iter()
        .filter(|a| a.thread_id == thread_id && matches!(a.status, ApprovalStatus::Pending))
        .collect()
}

pub fn cycle_permission_mode(mode: AgentPermissionMode) -> AgentPermissionMode {
    match mode {
        AgentPermissionMode::Ask => AgentPermissionMode::Write,
        AgentPermissionMode::Write => AgentPermissionMode::Auto,
        AgentPermissionMode::Auto => AgentPermissionMode::Bypass,
        AgentPermissionMode::Bypass => AgentPermissionMode::Readonly,
        AgentPermissionMode::Readonly => AgentPermissionMode::Ask,
    }
}

pub fn permission_mode_label(mode: AgentPermissionMode) -> &'static str {
    match mode {
        AgentPermissionMode::Ask => "询问",
        AgentPermissionMode::Write => "可写",
        AgentPermissionMode::Auto => "自动",
        AgentPermissionMode::Bypass => "放行",
        AgentPermissionMode::Readonly => "只读",
    }
}
