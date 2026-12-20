use super::super::*;
use wb_domain::now_ms;

pub(super) fn test_message(id: &str, thread: &str, content: &str) -> AgentMessage {
    AgentMessage {
        id: id.into(),
        thread_id: thread.into(),
        role: wb_domain::AgentRole::User,
        content: content.into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at: now_ms(),
        duration_ms: None,
    }
}

#[test]
fn body_search_finds_threads_and_excerpts() {
    let mut repo = MemoryWorkbenchRepository::new();
    repo.upsert_agent_message(test_message("m1", "t1", "今天讨论语音识别方案"));
    repo.upsert_agent_message(test_message("m2", "t1", "另一条不相关的内容"));
    repo.upsert_agent_message(test_message("m3", "t2", "完全不同的主题"));
    repo.upsert_agent_message(test_message("m4", "t3", ""));

    let hits = repo.agent_thread_ids_matching("语音");
    assert!(hits.contains("t1"), "matching thread must be reported");
    assert!(!hits.contains("t2"));
    // Empty messages must not panic or match everything.
    assert!(!hits.contains("t3"));

    let excerpt = repo.agent_message_excerpt("t1", "语音").unwrap();
    assert!(
        excerpt.contains("语音"),
        "excerpt should show the hit: {excerpt}"
    );
    assert!(repo.agent_message_excerpt("t2", "语音").is_none());

    // An empty query must stay cheap and match nothing.
    assert!(repo.agent_thread_ids_matching("").is_empty());
    assert!(repo.agent_message_excerpt("t1", "").is_none());
}

#[test]
fn body_search_is_case_insensitive() {
    let mut repo = MemoryWorkbenchRepository::new();
    repo.upsert_agent_message(test_message("m1", "t1", "Refactor The Parser"));
    assert!(repo.agent_thread_ids_matching("the parser").contains("t1"));
    assert!(repo.agent_thread_ids_matching("THE PARSER").contains("t1"));
}

#[test]
fn body_search_index_invalidates_on_message_changes() {
    let mut repo = MemoryWorkbenchRepository::new();
    repo.upsert_agent_message(test_message("m1", "t1", "alpha needle"));
    assert!(repo.agent_thread_ids_matching("needle").contains("t1"));

    // 改正文：旧命中要消失，新词要能搜到（索引按 serial 重建）。
    repo.upsert_agent_message(test_message("m1", "t1", "alpha haystack"));
    assert!(!repo.agent_thread_ids_matching("needle").contains("t1"));
    assert!(repo.agent_thread_ids_matching("haystack").contains("t1"));
    assert!(
        repo.agent_message_excerpt("t1", "haystack")
            .is_some_and(|e| e.contains("haystack"))
    );

    // 删线程：消息被清掉后不再命中。
    repo.clear_agent_messages("t1");
    assert!(!repo.agent_thread_ids_matching("haystack").contains("t1"));
}

#[test]
fn body_search_index_invalidates_on_import() {
    let mut repo = MemoryWorkbenchRepository::new();
    repo.upsert_agent_message(test_message("m1", "t1", "needle one"));
    assert!(repo.agent_thread_ids_matching("needle").contains("t1"));

    let mut snap = repo.export_snapshot();
    snap.agent_messages = vec![test_message("m2", "t2", "needle two")];
    repo.import_snapshot(snap);
    // import 把 serial 重设成磁盘值，可能与旧索引撞号；必须读到新正文。
    assert!(!repo.agent_thread_ids_matching("needle").contains("t1"));
    assert!(repo.agent_thread_ids_matching("needle").contains("t2"));
}

#[test]
fn clear_agent_messages_drops_queue_and_approvals() {
    let mut repo = MemoryWorkbenchRepository::new();
    let now = now_ms();
    let ws = AgentWorkspace {
        id: "ws1".into(),
        title: "t".into(),
        root_path: None,
        created_at: now,
        updated_at: now,
    };
    repo.upsert_agent_workspace(ws);
    let thread = AgentThread {
        id: "th1".into(),
        workspace_id: "ws1".into(),
        project_id: None,
        title: "会话".into(),
        model_ref: "builtin:workbench/local".into(),
        permission_mode: Default::default(),
        queue_json: Some(r#"["queued"]"#.into()),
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
    };
    repo.upsert_agent_thread(thread);
    repo.upsert_agent_message(AgentMessage {
        id: "m1".into(),
        thread_id: "th1".into(),
        role: wb_domain::AgentRole::User,
        content: "hi".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at: now,
        duration_ms: None,
    });
    repo.upsert_agent_approval(AgentApproval {
        id: "a1".into(),
        thread_id: "th1".into(),
        tool_call_id: None,
        tool_name: "task_create".into(),
        args_json: "{}".into(),
        summary: "x".into(),
        status: wb_domain::ApprovalStatus::Pending,
        created_at: now,
        resolved_at: None,
    });
    repo.clear_agent_messages("th1");
    assert!(repo.messages_for_thread("th1").is_empty());
    assert!(repo.list_agent_approvals().is_empty());
    let t = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == "th1")
        .unwrap();
    assert!(t.queue_json.is_none());
}

#[test]
fn truncate_agent_messages_keeps_earlier_turns() {
    let mut repo = MemoryWorkbenchRepository::new();
    let now = now_ms();
    repo.upsert_agent_message(AgentMessage {
        id: "m1".into(),
        thread_id: "th1".into(),
        role: wb_domain::AgentRole::User,
        content: "one".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at: now,
        duration_ms: None,
    });
    repo.upsert_agent_message(AgentMessage {
        id: "m2".into(),
        thread_id: "th1".into(),
        role: wb_domain::AgentRole::Assistant,
        content: "ok".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at: now + 1,
        duration_ms: None,
    });
    repo.upsert_agent_message(AgentMessage {
        id: "m3".into(),
        thread_id: "th1".into(),
        role: wb_domain::AgentRole::User,
        content: "two".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at: now + 2,
        duration_ms: None,
    });
    repo.upsert_agent_message(AgentMessage {
        id: "m4".into(),
        thread_id: "th1".into(),
        role: wb_domain::AgentRole::Assistant,
        content: "fail".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at: now + 3,
        duration_ms: None,
    });
    repo.truncate_agent_messages_at("th1", now + 2);
    let left: Vec<_> = repo
        .messages_for_thread("th1")
        .into_iter()
        .map(|m| m.content)
        .collect();
    assert_eq!(left, vec!["one".to_string(), "ok".to_string()]);
}
