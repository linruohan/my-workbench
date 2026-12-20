use super::*;
use wb_domain::AgentWorkspace;

#[test]
fn ask_gate_creates_pending_approval() {
    let mut repo = MemoryWorkbenchRepository::default();
    let now = now_ms();
    let ws = AgentWorkspace {
        id: "ws1".into(),
        title: "t".into(),
        root_path: None,
        created_at: now,
        updated_at: now,
    };
    repo.upsert_agent_workspace(ws);
    let thread = create_thread("ws1", "新会话", None);
    repo.upsert_agent_thread(thread.clone());

    let approval = create_approval_with_call(
        &thread.id,
        "task_create",
        &json!({"title":"x"}),
        "create",
        Some("call_1"),
    );
    repo.upsert_agent_approval(approval.clone());
    assert_eq!(pending_approvals_for_thread(&repo, &thread.id).len(), 1);

    let phase = resolve_approval(&mut repo, &approval.id, true, None).unwrap();
    let tool_content = match &phase {
        TurnPhase::Done(out) | TurnPhase::Continue(_, out) => out.tool_messages[0].content.clone(),
    };
    assert!(tool_content.contains("已批准"));
    assert_eq!(repo.list_tasks().len(), 1);
    assert!(pending_approvals_for_thread(&repo, &thread.id).is_empty());
}

#[test]
fn parse_tool_calls_from_openai_shape() {
    let resp = json!({
        "choices": [{
            "message": {
                "content": null,
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "task_list",
                        "arguments": "{}"
                    }
                }]
            }
        }]
    });
    let reply = parse_model_reply(&resp);
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].name, "task_list");
    assert_eq!(reply.prompt_tokens, None);
}

#[test]
fn permission_mode_cycles() {
    assert_eq!(
        cycle_permission_mode(AgentPermissionMode::Ask),
        AgentPermissionMode::Write
    );
    assert_eq!(
        cycle_permission_mode(AgentPermissionMode::Write),
        AgentPermissionMode::Auto
    );
    assert_eq!(
        cycle_permission_mode(AgentPermissionMode::Auto),
        AgentPermissionMode::Bypass
    );
    assert_eq!(
        cycle_permission_mode(AgentPermissionMode::Bypass),
        AgentPermissionMode::Readonly
    );
    assert_eq!(
        cycle_permission_mode(AgentPermissionMode::Readonly),
        AgentPermissionMode::Ask
    );
}

#[test]
fn slash_suggestions_filter_by_prefix() {
    let hits = slash_suggestions("/task");
    assert!(hits.iter().any(|c| c.invoke == "/task_list"));
    assert!(slash_suggestions("hello").is_empty());
    assert!(slash_suggestions("/search foo").is_empty());
    assert_eq!(apply_slash_completion("/ta", "/task_list"), "/task_list ");
    assert_eq!(apply_slash_completion("note\n/go", "/goal"), "note\n/goal ");
}

#[test]
fn first_user_turn_titles_new_thread_and_queue_fifo() {
    let mut repo = MemoryWorkbenchRepository::default();
    let now = now_ms();
    repo.upsert_agent_workspace(AgentWorkspace {
        id: "ws1".into(),
        title: "t".into(),
        root_path: None,
        created_at: now,
        updated_at: now,
    });
    let thread = create_thread("ws1", "新会话", None);
    repo.upsert_agent_thread(thread.clone());
    begin_user_turn(&mut repo, &thread, "整理今日任务清单");
    let titled = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == thread.id)
        .unwrap();
    assert_eq!(titled.title, "整理今日任务清单");

    assert_eq!(enqueue_user_text(&mut repo, &thread.id, "one"), 1);
    assert_eq!(enqueue_user_text(&mut repo, &thread.id, "two"), 2);
    assert_eq!(
        dequeue_user_text(&mut repo, &thread.id).as_deref(),
        Some("one")
    );
    assert_eq!(
        dequeue_user_text(&mut repo, &thread.id).as_deref(),
        Some("two")
    );
    assert_eq!(dequeue_user_text(&mut repo, &thread.id), None);
}

#[test]
fn queue_entries_can_be_removed_and_replaced() {
    let mut repo = MemoryWorkbenchRepository::default();
    let now = now_ms();
    repo.upsert_agent_workspace(AgentWorkspace {
        id: "ws1".into(),
        title: "t".into(),
        root_path: None,
        created_at: now,
        updated_at: now,
    });
    let thread = create_thread("ws1", "会话", None);
    repo.upsert_agent_thread(thread.clone());
    enqueue_user_text(&mut repo, &thread.id, "one");
    enqueue_user_text(&mut repo, &thread.id, "two");
    enqueue_user_text(&mut repo, &thread.id, "three");

    assert!(update_queued_user_text(
        &mut repo,
        &thread.id,
        1,
        "two-edited"
    ));
    let queued = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == thread.id)
        .map(|t| queued_user_texts(&t))
        .unwrap();
    assert_eq!(queued, vec!["one", "two-edited", "three"]);

    assert_eq!(remove_queued_user_text(&mut repo, &thread.id, 0), 2);
    let left = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == thread.id)
        .map(|t| queued_user_texts(&t))
        .unwrap();
    assert_eq!(left, vec!["two-edited", "three"]);

    // Out-of-range edits/removals change nothing.
    assert!(!update_queued_user_text(&mut repo, &thread.id, 9, "x"));
    assert_eq!(remove_queued_user_text(&mut repo, &thread.id, 9), 2);
}

#[test]
fn compact_folds_old_messages_into_one_summary() {
    let mut repo = MemoryWorkbenchRepository::default();
    let now = now_ms();
    repo.upsert_agent_workspace(AgentWorkspace {
        id: "ws1".into(),
        title: "t".into(),
        root_path: None,
        created_at: now,
        updated_at: now,
    });
    let thread = create_thread("ws1", "会话", None);
    repo.upsert_agent_thread(thread.clone());
    for i in 0..10 {
        begin_user_turn(&mut repo, &thread, &format!("问题 {i}"));
    }
    assert_eq!(repo.messages_for_thread(&thread.id).len(), 10);

    let removed = compact_thread_history(&mut repo, &thread.id, 4);
    assert_eq!(removed, 6);
    let after = repo.messages_for_thread(&thread.id);
    assert_eq!(after.len(), 5);
    assert_eq!(after[0].role, AgentRole::System);
    assert!(after[0].content.contains("上下文摘要"));
    assert!(after[0].content.contains("问题 0"));

    // Compacting an already-short history is a no-op.
    assert_eq!(compact_thread_history(&mut repo, &thread.id, 4), 0);
}
