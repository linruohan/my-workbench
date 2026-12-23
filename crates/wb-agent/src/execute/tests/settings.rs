//! 搜索、设置与定时通知工具。

use super::super::*;
use serde_json::json;

#[test]
fn search_settings_and_host_tool_list() {
    let mut repo = MemoryWorkbenchRepository::default();
    let _ = repo.create_task("搜索专用任务 xyz", None);
    let _ = repo.create_note("note", "正文含 xyz 关键字");
    let found = execute_tool(&mut repo, "search", &json!({ "query": "xyz" }), None).unwrap();
    assert!(found.ok);
    assert!(found.content.contains("xyz"));
    assert!(!found.content.contains("note ·"));
    let leftover =
        execute_tool(&mut repo, "note_search", &json!({ "query": "xyz" }), None).unwrap();
    assert!(leftover.content.contains("note"));

    let set = execute_tool(
        &mut repo,
        "settings_set",
        &json!({ "key": "personality", "value": "简洁" }),
        None,
    )
    .unwrap();
    assert!(set.ok);
    let get = execute_tool(
        &mut repo,
        "settings_get",
        &json!({ "key": "personality" }),
        None,
    )
    .unwrap();
    assert!(get.content.contains("简洁"));

    let tools = execute_tool(&mut repo, "host_tool_list", &json!({}), None).unwrap();
    assert!(tools.content.contains("search"));
    assert!(tools.content.contains("present"));
    assert!(tools.content.contains("note_list"));
    assert!(!tools.content.contains("note_create"));
}

#[test]
fn schedule_create_enable_delete() {
    let mut repo = MemoryWorkbenchRepository::default();
    let created = execute_tool(
        &mut repo,
        "schedule_create",
        &json!({
            "title": "晨报",
            "command": "总结今日任务",
            "preset": "daily",
            "atTime": "08:30"
        }),
        None,
    )
    .unwrap();
    assert!(created.ok);
    let id = repo.list_timed_tasks()[0].id.clone();
    let viewed = execute_tool(
        &mut repo,
        "schedule_view",
        &json!({ "scheduleId": id }),
        None,
    )
    .unwrap();
    assert!(viewed.content.contains("晨报"));
    let edited = execute_tool(
        &mut repo,
        "schedule_edit",
        &json!({ "scheduleId": id, "title": "晚报" }),
        None,
    )
    .unwrap();
    assert!(edited.ok);
    assert_eq!(repo.get_timed_task(&id).unwrap().title, "晚报");
    let note = execute_tool(
        &mut repo,
        "notification_create",
        &json!({ "title": "测试通知", "body": "hello" }),
        None,
    )
    .unwrap();
    assert!(note.ok);
    assert!(!repo.list_notifications().is_empty());
    let off = execute_tool(
        &mut repo,
        "schedule_enable",
        &json!({ "scheduleId": id, "enabled": false }),
        None,
    )
    .unwrap();
    assert!(off.ok);
    assert!(!repo.get_timed_task(&id).unwrap().enabled);
    let del = execute_tool(
        &mut repo,
        "schedule_delete",
        &json!({ "scheduleId": id }),
        None,
    )
    .unwrap();
    assert!(del.ok);
    assert!(repo.list_timed_tasks().is_empty());
}
