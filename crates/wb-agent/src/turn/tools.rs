//! 工具调用落盘、审批草稿与消息拼装。

use super::*;

pub(in crate::turn) fn ledger(
    repo: &mut MemoryWorkbenchRepository,
    thread_id: &str,
    kind: &str,
    name: &str,
    detail: &str,
    ok: Option<bool>,
    duration_ms: Option<u64>,
) {
    let detail: String = detail.chars().take(160).collect();
    repo.append_agent_event(AgentEvent {
        id: create_id(now_ms()),
        thread_id: thread_id.to_string(),
        kind: kind.to_string(),
        name: name.to_string(),
        detail,
        ok,
        duration_ms,
        created_at: now_ms(),
    });
}

pub(in crate::turn) fn dispatch_tool_calls(
    repo: &mut MemoryWorkbenchRepository,
    thread: &AgentThread,
    calls: &[PlannedCall],
    workspace_root: Option<&str>,
) -> (Vec<AgentMessage>, Option<String>, bool) {
    let mut msgs = Vec::new();
    let mut open_view = None;
    let mut asked = false;
    for call in calls {
        let mut gate = check_gate(&call.name, thread.permission_mode);
        if thread.permission_mode == AgentPermissionMode::Auto
            && matches!(gate, ToolGate::Ask)
            && command_allow_key(&call.name, &call.args)
                .is_some_and(|key| thread.allowed_commands.iter().any(|item| item == &key))
        {
            gate = ToolGate::Run;
        }
        match gate {
            ToolGate::Block => {
                ledger(
                    repo,
                    &thread.id,
                    "tool_blocked",
                    &call.name,
                    "当前权限模式禁止此工具",
                    Some(false),
                    None,
                );
                msgs.push(tool_msg(
                    &thread.id,
                    &call.name,
                    Some(&call.id),
                    "当前权限模式禁止此工具",
                ));
            }
            ToolGate::Ask => {
                asked = true;
                let approval = create_approval_with_call(
                    &thread.id,
                    &call.name,
                    &call.args,
                    &format!("请求执行 {}（{}）", call.name, call.id),
                    Some(&call.id),
                );
                repo.upsert_agent_approval(approval.clone());
                ledger(
                    repo,
                    &thread.id,
                    "tool_pending",
                    &call.name,
                    &approval.summary,
                    None,
                    None,
                );
                msgs.push(tool_msg(
                    &thread.id,
                    &call.name,
                    Some(&call.id),
                    &format!("等待审批：{}（{}）", approval.summary, approval.id),
                ));
            }
            ToolGate::Run => {
                // A question is not answered by the runtime: park it as a pending
                // approval so the turn stops until the user replies.
                if call.name == "ask_user_question" {
                    asked = true;
                    let question = call
                        .args
                        .get("question")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let approval = create_approval_with_call(
                        &thread.id,
                        "ask_user_question",
                        &call.args,
                        if question.is_empty() {
                            "Agent 有问题需要你回答"
                        } else {
                            &question
                        },
                        Some(&call.id),
                    );
                    repo.upsert_agent_approval(approval.clone());
                    msgs.push(tool_msg(
                        &thread.id,
                        &call.name,
                        Some(&call.id),
                        &format!("等待回答：{question}（{}）", approval.id),
                    ));
                    continue;
                }
                let args = with_thread_id(&call.args, &thread.id);
                let started = std::time::Instant::now();
                let result =
                    execute_tool(repo, &call.name, &args, workspace_root).unwrap_or_else(|e| {
                        ToolResult {
                            ok: false,
                            content: e.to_string(),
                            open_view: None,
                        }
                    });
                let elapsed = started.elapsed().as_millis() as u64;
                if result.open_view.is_some() {
                    open_view = result.open_view.clone();
                }
                let mut msg = tool_msg(&thread.id, &call.name, Some(&call.id), &result.content);
                msg.duration_ms = Some(elapsed);
                ledger(
                    repo,
                    &thread.id,
                    "tool_ran",
                    &call.name,
                    &result.content,
                    Some(result.ok),
                    Some(elapsed),
                );
                msgs.push(msg);
            }
        }
    }
    (msgs, open_view, asked)
}

/// Approve or deny a pending tool approval and optionally execute it.
pub(in crate::turn) fn current_tool_round(history: &[AgentMessage]) -> usize {
    history
        .iter()
        .filter(|m| {
            m.role == AgentRole::Assistant
                && m.tool_calls_json.as_ref().is_some_and(|s| !s.is_empty())
        })
        .count()
}

pub(in crate::turn) fn create_approval_with_call(
    thread_id: &str,
    tool_name: &str,
    args: &Value,
    summary: &str,
    tool_call_id: Option<&str>,
) -> AgentApproval {
    let now = now_ms();
    AgentApproval {
        id: create_id(now),
        thread_id: thread_id.into(),
        tool_call_id: tool_call_id.map(|s| s.into()),
        tool_name: tool_name.into(),
        args_json: args.to_string(),
        summary: summary.into(),
        status: ApprovalStatus::Pending,
        created_at: now,
        resolved_at: None,
    }
}

pub(in crate::turn) fn tool_msg(
    thread_id: &str,
    tool: &str,
    call_id: Option<&str>,
    content: &str,
) -> AgentMessage {
    AgentMessage {
        id: create_id(now_ms()),
        thread_id: thread_id.into(),
        role: AgentRole::Tool,
        content: content.into(),
        tool_name: Some(tool.into()),
        tool_call_id: call_id.map(|s| s.into()),
        tool_calls_json: None,
        duration_ms: None,
        created_at: now_ms(),
    }
}

pub(in crate::turn) fn tool_names(calls: &[PlannedCall]) -> String {
    calls
        .iter()
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(in crate::turn) fn with_thread_id(args: &Value, thread_id: &str) -> Value {
    let mut out = args.clone();
    if let Some(obj) = out.as_object_mut() {
        if !obj.contains_key("threadId") {
            obj.insert("threadId".into(), Value::String(thread_id.into()));
        }
    } else {
        out = json!({ "threadId": thread_id });
        if let Some(obj) = args.as_object() {
            if let Some(merged) = out.as_object_mut() {
                for (k, v) in obj {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
    }
    out
}
