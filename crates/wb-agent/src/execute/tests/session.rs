//! 旧会话、记忆、待办与子智能体冻结。

use super::super::*;
use serde_json::json;

#[test]
fn goal_and_session_trace() {
    use wb_domain::{AgentMessage, AgentRole, AgentThread};
    use wb_store::now_ms;
    let mut repo = MemoryWorkbenchRepository::default();
    let now = now_ms();
    let thread = AgentThread {
        id: "th-goal".into(),
        workspace_id: "ws".into(),
        project_id: None,
        title: "t".into(),
        model_ref: wb_domain::BUILTIN_MODEL_REF.into(),
        permission_mode: Default::default(),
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
    };
    repo.upsert_agent_thread(thread);
    repo.upsert_agent_message(AgentMessage {
        id: "m1".into(),
        thread_id: "th-goal".into(),
        role: AgentRole::User,
        content: "你好 goal-trace".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        duration_ms: None,
        created_at: now,
    });
    repo.upsert_agent_message(AgentMessage {
        id: "m2".into(),
        thread_id: "th-goal".into(),
        role: AgentRole::Assistant,
        content: "助手回复 alpha".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        duration_ms: None,
        created_at: now + 1,
    });
    repo.upsert_agent_message(AgentMessage {
        id: "m3".into(),
        thread_id: "th-goal".into(),
        role: AgentRole::User,
        content: "最新用户".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        duration_ms: None,
        created_at: now + 2,
    });
    let frozen = execute_tool(
        &mut repo,
        "create_goal",
        &json!({ "objective": "完成迁移", "maxRounds": 3 }),
        None,
    )
    .unwrap();
    assert!(!frozen.ok);
    assert!(frozen.content.contains("只读"));
    crate::create_goal(&mut repo, "th-goal", "完成迁移", Some(3)).unwrap();
    let got = execute_tool(&mut repo, "get_goal", &json!({}), None).unwrap();
    assert!(got.content.contains("完成迁移"));
    crate::update_goal(&mut repo, "th-goal", "tick", None).unwrap();
    let trace = execute_tool(
        &mut repo,
        "session_trace",
        &json!({ "threadId": "th-goal" }),
        None,
    )
    .unwrap();
    assert!(trace.content.contains("goal-trace"));

    let ev = execute_tool(
        &mut repo,
        "session_event_search",
        &json!({ "query": "alpha", "threadId": "th-goal" }),
        None,
    )
    .unwrap();
    assert!(ev.ok);
    assert!(ev.content.contains("alpha"));

    let read = execute_tool(
        &mut repo,
        "session_event_read",
        &json!({ "seq": 2, "threadId": "th-goal", "neighbors": 1 }),
        None,
    )
    .unwrap();
    assert!(read.content.contains("#2"));

    let et = execute_tool(
        &mut repo,
        "session_event_trace",
        &json!({ "seq": 2, "threadId": "th-goal" }),
        None,
    )
    .unwrap();
    assert!(et.ok);

    let idle = crate::prepare_goal_idle_round(&mut repo, "th-goal");
    assert!(
        idle.is_some(),
        "goal={:?}",
        crate::get_goal(&repo, "th-goal")
    );

    crate::update_goal(&mut repo, "th-goal", "clear", None).unwrap();
}

#[test]
fn memory_and_todo_tools() {
    let mut repo = MemoryWorkbenchRepository::default();
    let thread =
        crate::turn::create_thread(&repo.list_agent_workspaces()[0].id.clone(), "todo", None);
    let thread_id = thread.id.clone();
    repo.upsert_agent_thread(thread);
    let add = execute_tool(
        &mut repo,
        "memory_add",
        &json!({ "text": "喜欢简洁回复" }),
        None,
    )
    .unwrap();
    assert!(add.ok);
    let list = execute_tool(&mut repo, "memory_list", &json!({}), None).unwrap();
    assert!(list.content.contains("喜欢简洁回复"));

    let todos = execute_tool(
        &mut repo,
        "todo_write",
        &json!({
            "merge": false,
            "threadId": thread_id,
            "todos": [{ "id": "1", "content": "写测试", "status": "pending" }]
        }),
        None,
    )
    .unwrap();
    assert!(!todos.ok, "{}", todos.content);
    crate::write_todos(
        &mut repo,
        &thread_id,
        vec![crate::SessionTodo {
            id: "1".into(),
            content: "写测试".into(),
            status: "pending".into(),
        }],
        false,
    )
    .unwrap();
    let listed = execute_tool(
        &mut repo,
        "todo_list",
        &json!({ "threadId": thread_id }),
        None,
    )
    .unwrap();
    assert!(listed.content.contains("写测试"));
    let snap = repo.export_snapshot();
    let mut restored = MemoryWorkbenchRepository::new();
    restored.import_snapshot(snap);
    assert!(
        restored
            .get_agent_thread(&thread_id)
            .unwrap()
            .session_todos
            .iter()
            .any(|todo| todo.content == "写测试")
    );
}

#[test]
fn subagent_and_aliases() {
    update_prefs(|prefs| {
        prefs.agent.subagents = vec![json!({
            "name": "researcher",
            "description": "调研助手",
            "prompt": "简洁回答"
        })];
        prefs.agent.hooks = vec![json!({
            "event": "task_complete",
            "title": "完成提示",
            "enabled": true
        })];
        Ok(())
    })
    .unwrap();

    let mut repo = MemoryWorkbenchRepository::default();
    let parent = crate::turn::create_thread("ws", "主会话", None);
    let parent_id = parent.id.clone();
    repo.upsert_agent_thread(parent);

    let listed = execute_tool(&mut repo, "subagent_list", &json!({}), None).unwrap();
    assert!(listed.content.contains("researcher"));
    let hooks = execute_tool(&mut repo, "hook_list", &json!({}), None).unwrap();
    assert!(hooks.content.contains("完成提示"));

    let spawned = execute_tool(
        &mut repo,
        "subagent",
        &json!({
            "threadId": parent_id,
            "name": "researcher",
            "task": "查一下缺口",
            "wait": true
        }),
        None,
    )
    .unwrap();
    assert!(!spawned.ok);
    assert!(spawned.content.contains("只读"));
    assert_eq!(repo.list_agent_threads().len(), 1);

    let agents = execute_tool(
        &mut repo,
        "list_agents",
        &json!({ "threadId": parent_id }),
        None,
    )
    .unwrap();
    assert!(agents.content.contains("没有托管") || agents.content.contains("托管"));

    let model = execute_tool(
        &mut repo,
        "session_set_model",
        &json!({ "threadId": parent_id, "modelRef": "openai/gpt-4o-mini" }),
        None,
    )
    .unwrap();
    assert!(!model.ok);
    assert!(model.content.contains("只读"));

    let host = execute_tool(
        &mut repo,
        "host_tool_run",
        &json!({ "toolId": "git", "args": "--version" }),
        None,
    )
    .unwrap();
    if managed_tool_block_reason("git").is_some() {
        assert!(!host.ok);
        assert!(host.content.contains("不能调用"), "{}", host.content);
    } else {
        assert!(host.ok, "{}", host.content);
    }

    let echoed = execute_tool(
        &mut repo,
        "shell",
        &json!({ "command": "echo wb-tool-gate" }),
        None,
    )
    .unwrap();
    assert!(echoed.ok, "{}", echoed.content);
    assert!(echoed.content.contains("wb-tool-gate"));

    if managed_tool_block_reason("php").is_some() {
        let blocked = execute_tool(
            &mut repo,
            "shell",
            &json!({ "command": "echo keep && php -v" }),
            None,
        )
        .unwrap();
        assert!(!blocked.ok, "{}", blocked.content);
        assert!(blocked.content.contains("不能调用"), "{}", blocked.content);
    }

    let save = execute_tool(
        &mut repo,
        "memory_save",
        &json!({ "text": "别名记忆" }),
        None,
    )
    .unwrap();
    assert!(save.ok);
}
