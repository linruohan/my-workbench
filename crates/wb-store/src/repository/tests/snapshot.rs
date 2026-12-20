use super::super::*;
use wb_domain::now_ms;

#[test]
fn snapshot_round_trip() {
    let mut repo = MemoryWorkbenchRepository::new();
    repo.create_task("hello", None);
    let snap = repo.export_snapshot();
    let json = serde_json::to_string(&snap).unwrap();
    let parsed: WorkbenchSnapshot = serde_json::from_str(&json).unwrap();
    let mut repo2 = MemoryWorkbenchRepository::new();
    repo2.import_snapshot(parsed);
    assert_eq!(repo2.list_tasks().len(), 1);
    assert_eq!(repo2.list_tasks()[0].title, "hello");
}

#[test]
fn agent_events_round_trip_and_cap() {
    let mut repo = MemoryWorkbenchRepository::new();
    for i in 0..405 {
        repo.append_agent_event(AgentEvent {
            id: format!("e{i}"),
            thread_id: "th".into(),
            kind: "tool_ran".into(),
            name: "read".into(),
            detail: i.to_string(),
            ok: Some(true),
            duration_ms: None,
            created_at: i,
        });
    }
    repo.append_agent_event(AgentEvent {
        id: "other".into(),
        thread_id: "other".into(),
        kind: "tool_ran".into(),
        name: "read".into(),
        detail: "keep".into(),
        ok: Some(true),
        duration_ms: None,
        created_at: 1,
    });
    let events = repo.agent_events_for_thread("th");
    assert_eq!(events.len(), 400);
    assert_eq!(events[0].detail, "5");
    assert_eq!(events.last().unwrap().detail, "404");
    let snap = repo.export_snapshot();
    let mut repo2 = MemoryWorkbenchRepository::new();
    repo2.import_snapshot(snap);
    assert_eq!(repo2.agent_events_for_thread("other").len(), 1);
    repo2.delete_agent_thread("th");
    assert!(repo2.agent_events_for_thread("th").is_empty());
}

#[test]
fn tasks_timed_and_agent_session_round_trip() {
    let mut repo = MemoryWorkbenchRepository::new();
    repo.create_task("买菜", None);
    let now = now_ms();
    let timed = wb_domain::create_timed_task_draft(Some("晨报"), Some("总结今日"), None, Some(now));
    let timed_id = timed.id.clone();
    repo.upsert_timed_task(timed);
    let ws = repo.list_agent_workspaces()[0].id.clone();
    let thread = AgentThread {
        id: "th-keep".into(),
        workspace_id: ws,
        project_id: None,
        title: "持久会话".into(),
        model_ref: wb_domain::BUILTIN_MODEL_REF.into(),
        permission_mode: Default::default(),
        queue_json: None,
        web_url: None,
        archived_at: None,
        pinned_at: None,
        session_todos: vec![wb_domain::AgentSessionTodo {
            id: "1".into(),
            content: "写测试".into(),
            status: "pending".into(),
        }],
        session_goal: Some(wb_domain::AgentSessionGoal {
            objective: "把数据落盘".into(),
            status: "active".into(),
            max_rounds: Some(3),
            rounds_started: 1,
            blocked_after: 3,
        }),
        cwd: Some("D:/work".into()),
        draft: Some("还没发送".into()),
        allowed_commands: Vec::new(),
        created_at: now,
        updated_at: now,
    };
    repo.upsert_agent_thread(thread);
    repo.upsert_agent_message(AgentMessage {
        id: "m-keep".into(),
        thread_id: "th-keep".into(),
        role: wb_domain::AgentRole::User,
        content: "你好".into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at: now,
        duration_ms: None,
    });

    let snap = repo.export_snapshot();
    let json = serde_json::to_string(&snap).unwrap();
    let parsed: crate::snapshot::WorkbenchSnapshot = serde_json::from_str(&json).unwrap();
    let mut restored = MemoryWorkbenchRepository::new();
    restored.import_snapshot(parsed);

    assert_eq!(restored.list_tasks()[0].title, "买菜");
    assert_eq!(restored.get_timed_task(&timed_id).unwrap().title, "晨报");
    assert_eq!(
        restored.get_timed_task(&timed_id).unwrap().command,
        "总结今日"
    );
    let thread = restored.get_agent_thread("th-keep").unwrap();
    assert_eq!(thread.session_todos[0].content, "写测试");
    assert_eq!(
        thread.session_goal.as_ref().unwrap().objective,
        "把数据落盘"
    );
    assert_eq!(thread.cwd.as_deref(), Some("D:/work"));
    assert_eq!(thread.draft.as_deref(), Some("还没发送"));
    assert_eq!(restored.messages_for_thread("th-keep")[0].content, "你好");
}

#[test]
fn timed_runs_follow_the_task() {
    let mut repo = MemoryWorkbenchRepository::new();
    let now = now_ms();
    let task = wb_domain::create_timed_task_draft(Some("晨报"), None, None, Some(now));
    let id = task.id.clone();
    repo.upsert_timed_task(task);
    repo.append_timed_run(TimedRunRecord {
        id: "run-1".into(),
        task_id: id.clone(),
        ran_at: now,
        status: wb_domain::TimedRunOutcome::Executed,
    });
    repo.append_timed_run(TimedRunRecord {
        id: "run-2".into(),
        task_id: id.clone(),
        ran_at: now + 1,
        status: wb_domain::TimedRunOutcome::Skipped,
    });
    let runs = repo.list_timed_runs(&id);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].status, wb_domain::TimedRunOutcome::Skipped);
    let snap = repo.export_snapshot();
    let mut restored = MemoryWorkbenchRepository::new();
    restored.import_snapshot(snap);
    assert_eq!(restored.list_timed_runs(&id).len(), 2);
    restored.delete_timed_task(&id);
    assert!(restored.list_timed_runs(&id).is_empty());
}

#[test]
fn manual_order_round_trips_through_snapshot() {
    let mut repo = MemoryWorkbenchRepository::new();
    repo.set_today_order(vec!["b".into(), "a".into()]);
    repo.set_board_order("backlog", vec!["c".into(), "a".into()]);
    // 写同样的顺序不应该再弄脏仓库。
    repo.clear_dirty();
    repo.set_today_order(vec!["b".into(), "a".into()]);
    assert!(!repo.is_dirty());

    let snap = repo.export_snapshot();
    let mut restored = MemoryWorkbenchRepository::new();
    restored.import_snapshot(snap);
    assert_eq!(restored.today_order(), ["b", "a"]);
    assert_eq!(restored.board_order("backlog"), ["c", "a"]);
    assert!(restored.board_order("done").is_empty());
}

#[test]
fn archivable_done_tasks_only_takes_whole_old_subtrees() {
    let mut repo = MemoryWorkbenchRepository::new();
    let cutoff = 10_000;
    let mut done_tree = create_task_draft("旧的已完成", None, None, None);
    done_tree.is_done = true;
    done_tree.done_on = Some(1_000);
    done_tree.updated_at = 1_000;
    repo.upsert_task(done_tree.clone());
    let mut old_child = create_task_draft("旧子任务", Some(&done_tree.id), None, None);
    old_child.parent_id = Some(done_tree.id.clone());
    old_child.is_done = true;
    old_child.done_on = Some(2_000);
    old_child.updated_at = 2_000;
    repo.upsert_task(old_child.clone());

    // 父任务旧、完成，但还有一个刚完成 / 没完成的子任务 → 两代都不收。
    let mut fresh_tree = create_task_draft("父任务", None, None, None);
    fresh_tree.is_done = true;
    fresh_tree.done_on = Some(1_000);
    fresh_tree.updated_at = 1_000;
    repo.upsert_task(fresh_tree.clone());
    let mut open_child = create_task_draft("还没做的", None, None, None);
    open_child.parent_id = Some(fresh_tree.id.clone());
    open_child.updated_at = 500;
    repo.upsert_task(open_child.clone());

    // 最近完成的不收。
    let mut recent = create_task_draft("今天完成", None, None, None);
    recent.is_done = true;
    recent.done_on = Some(50_000);
    recent.updated_at = 50_000;
    repo.upsert_task(recent.clone());

    // 父任务还开着、子任务早就完成：子任务自己可以归档（不要求父任务达标），
    // 删的是子任务自己，父任务不受影响。
    let mut open_parent = create_task_draft("还开着的父任务", None, None, None);
    open_parent.updated_at = 500;
    repo.upsert_task(open_parent.clone());
    let mut old_kid = create_task_draft("早就完成的子任务", None, None, None);
    old_kid.parent_id = Some(open_parent.id.clone());
    old_kid.is_done = true;
    old_kid.done_on = Some(2_000);
    old_kid.updated_at = 2_000;
    repo.upsert_task(old_kid.clone());

    let mut ids: Vec<String> = repo
        .archivable_done_tasks(cutoff)
        .into_iter()
        .map(|t| t.id)
        .collect();
    ids.sort();
    let mut want = vec![
        done_tree.id.clone(),
        old_child.id.clone(),
        old_kid.id.clone(),
    ];
    want.sort();
    assert_eq!(ids, want);
}
