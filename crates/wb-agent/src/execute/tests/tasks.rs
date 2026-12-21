//! 任务、项目、标签、提醒与计时工具。

use super::super::*;
use serde_json::json;

#[test]
fn task_project_tag_note_roundtrip() {
    let mut repo = MemoryWorkbenchRepository::default();
    let t = execute_tool(
        &mut repo,
        "task_create",
        &json!({ "title": "写工具" }),
        None,
    )
    .unwrap();
    assert!(t.ok);
    let task_id = repo.list_tasks()[0].id.clone();

    let p = execute_tool(
        &mut repo,
        "project_create",
        &json!({ "title": "Agent" }),
        None,
    )
    .unwrap();
    assert!(p.ok);

    let tag = execute_tool(&mut repo, "tag_create", &json!({ "title": "核心" }), None).unwrap();
    assert!(tag.ok);
    let tag_id = repo.list_tags()[0].id.clone();

    let add = execute_tool(
        &mut repo,
        "tag_add",
        &json!({ "taskId": task_id, "tagId": tag_id }),
        None,
    )
    .unwrap();
    assert!(add.ok);

    let created = repo.create_note("备忘", "hello");
    let note = execute_tool(
        &mut repo,
        "note_create",
        &json!({ "title": "不该写入", "body": "hello" }),
        None,
    )
    .unwrap();
    assert!(!note.ok);
    assert!(note.content.contains("知识库"));
    let listed = execute_tool(&mut repo, "note_list", &json!({}), None).unwrap();
    assert!(listed.content.contains(&created.title));
    assert!(!listed.content.contains("不该写入"));

    let incomplete = execute_tool(
        &mut repo,
        "task_complete",
        &json!({ "taskId": task_id }),
        None,
    )
    .unwrap();
    assert!(incomplete.ok);
    let reopen = execute_tool(
        &mut repo,
        "task_incomplete",
        &json!({ "taskId": task_id }),
        None,
    )
    .unwrap();
    assert!(reopen.ok);
    assert!(!repo.get_task(&task_id).unwrap().is_done);

    let list = execute_tool(&mut repo, "project_list", &json!({}), None).unwrap();
    assert!(list.content.contains("Agent"));
}

#[test]
fn task_create_reads_a_deadline_clock() {
    let mut repo = MemoryWorkbenchRepository::default();
    let created = execute_tool(
        &mut repo,
        "task_create",
        &json!({ "title": "截止明天 15:00 交报告 提前10分钟" }),
        None,
    )
    .unwrap();
    assert!(created.ok);
    let task = repo
        .list_tasks()
        .into_iter()
        .find(|task| task.title.contains("交报告"))
        .expect("created");
    assert!(task.deadline_with_time.is_some());
    assert!(task.due_with_time.is_none());
    assert_eq!(
        task.deadline_remind_at,
        task.deadline_with_time.map(|due| due - 10 * 60_000)
    );
}

#[test]
fn reminder_can_target_the_deadline() {
    let mut repo = MemoryWorkbenchRepository::default();
    let mut task = repo.create_task("两边都有", None);
    let id = task.id.clone();
    task.due_with_time = Some(1_700_000_000_000);
    task.deadline_with_time = Some(1_700_000_600_000);
    repo.upsert_task(task);
    let r = execute_tool(
        &mut repo,
        "task_set_reminder",
        &json!({ "taskId": id, "remindOption": "m15", "target": "deadline" }),
        None,
    )
    .unwrap();
    assert!(r.ok);
    let saved = repo.get_task(&id).unwrap();
    assert!(saved.remind_at.is_none());
    assert_eq!(
        saved.deadline_remind_at,
        Some(1_700_000_600_000 - 15 * 60_000)
    );
}

#[test]
fn timer_add_updates_spent() {
    let mut repo = MemoryWorkbenchRepository::default();
    let t = repo.create_task("计时", None);
    let id = t.id.clone();
    let r = execute_tool(
        &mut repo,
        "timer_add",
        &json!({ "taskId": id, "minutes": 2 }),
        None,
    )
    .unwrap();
    assert!(r.ok);
    assert_eq!(repo.get_task(&id).unwrap().time_spent, 120_000);
}

#[test]
fn task_note_schedule_and_timer_tools() {
    let mut repo = MemoryWorkbenchRepository::default();
    execute_tool(
        &mut repo,
        "task_create",
        &json!({ "title": "写文档" }),
        None,
    )
    .unwrap();
    let id = repo.list_tasks()[0].id.clone();
    let updated = execute_tool(
        &mut repo,
        "task_update",
        &json!({ "taskId": id, "notes": "先写大纲", "timeEstimateMinutes": 25 }),
        None,
    )
    .unwrap();
    assert!(updated.ok);
    let scheduled = execute_tool(
        &mut repo,
        "task_schedule",
        &json!({ "taskId": id, "dueDay": "2026-11-21" }),
        None,
    )
    .unwrap();
    assert!(scheduled.ok);
    assert_eq!(
        repo.get_task(&id).unwrap().due_day.as_deref(),
        Some("2026-11-21")
    );
    let child = execute_tool(
        &mut repo,
        "task_add_subtask",
        &json!({ "parentId": id, "title": "小节" }),
        None,
    )
    .unwrap();
    assert!(child.ok);
    let blocked = execute_tool(&mut repo, "timer_start", &json!({ "taskId": id }), None).unwrap();
    assert!(!blocked.ok);
    repo.create_note("备忘", "关键词甲");
    let frozen = execute_tool(
        &mut repo,
        "note_update",
        &json!({ "title": "备忘", "body": "不该改" }),
        None,
    )
    .unwrap();
    assert!(!frozen.ok);
    let found = execute_tool(
        &mut repo,
        "note_search",
        &json!({ "query": "关键词甲" }),
        None,
    )
    .unwrap();
    assert!(found.content.contains("备忘"));
    let got = execute_tool(&mut repo, "task_get", &json!({ "taskId": id }), None).unwrap();
    assert!(got.content.contains("小节"));
}
