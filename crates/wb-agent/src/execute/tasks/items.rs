//! 任务增删改查与排期。

use super::super::*;

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
) -> Result<ToolResult> {
    match name {
        "task_list" => {
            let q = args.get("query").and_then(|v| v.as_str());
            let pid = args.get("projectId").and_then(|v| v.as_str());
            let tasks = repo.list_tasks();
            let filtered: Vec<_> = tasks
                .iter()
                .filter(|t| pid.map(|p| t.project_id == p).unwrap_or(true))
                .filter(|t| {
                    q.map(|q| t.title.contains(q) || t.notes.contains(q))
                        .unwrap_or(true)
                })
                .map(|t| {
                    format!(
                        "- [{}] {} ({})",
                        if t.is_done { "x" } else { " " },
                        t.title,
                        t.id
                    )
                })
                .collect();
            Ok(ToolResult::ok_text(if filtered.is_empty() {
                "（无任务）".into()
            } else {
                filtered.join("\n")
            }))
        }
        "task_create" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名");
            let pid = args.get("projectId").and_then(|v| v.as_str());
            let t = create_task_from_phrase(repo, title, pid);
            Ok(ToolResult::ok_text(format!(
                "已创建任务 {} · {}",
                t.id, t.title
            )))
        }
        "task_complete" => {
            let id = args
                .get("taskId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 taskId"))?;
            match repo.complete_task(id) {
                Some(t) => Ok(ToolResult::ok_text(format!("已完成：{}", t.title))),
                None => Ok(ToolResult::err_text("任务不存在")),
            }
        }
        "task_incomplete" | "task_reopen" => {
            let task = match resolve_task(repo, args) {
                Ok(t) => t,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            match repo.incomplete_task(&task.id) {
                Some(t) => Ok(ToolResult::ok_text(format!("已重开：{}", t.title))),
                None => Ok(ToolResult::err_text("任务不存在")),
            }
        }
        "task_get" => {
            let task = match resolve_task(repo, args) {
                Ok(t) => t,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            let subs: Vec<_> = repo
                .list_tasks()
                .into_iter()
                .filter(|t| t.parent_id.as_deref() == Some(task.id.as_str()))
                .map(|t| {
                    format!(
                        "  - [{}] {} ({})",
                        if t.is_done { "x" } else { " " },
                        t.title,
                        t.id
                    )
                })
                .collect();
            let mut text = format_task_detail(&task);
            if !subs.is_empty() {
                text.push_str("\n子任务:\n");
                text.push_str(&subs.join("\n"));
            }
            Ok(ToolResult::ok_text(text))
        }
        "task_list_today" => {
            let today = format_local_day(now_ms());
            let lines: Vec<_> = repo
                .list_tasks()
                .into_iter()
                .filter(|t| !t.is_done && t.parent_id.is_none() && is_today_member(t, &today))
                .map(|t| format!("- {} ({})", t.title, t.id))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "今日没有任务".into()
            } else {
                format!("今日 {} 项\n{}", lines.len(), lines.join("\n"))
            }))
        }
        "task_update" => {
            let task = match resolve_task(repo, args) {
                Ok(t) => t,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            let Some(mut next) = repo.get_task(&task.id).cloned() else {
                return Ok(ToolResult::err_text("任务不存在"));
            };
            if let Some(title) = arg_str(args, &["title"]) {
                if args.get("taskId").is_some() || args.get("id").is_some() {
                    next.title = title.to_string();
                }
            }
            if let Some(notes) = args.get("notes").and_then(|v| v.as_str()) {
                next.notes = notes.to_string();
            }
            if let Some(pid) = arg_str(args, &["projectId"]) {
                next.project_id = pid.to_string();
            }
            if let Some(mins) = args.get("timeEstimateMinutes").and_then(|v| v.as_i64()) {
                next.time_estimate = mins * 60_000;
            }
            next.updated_at = now_ms();
            let title = next.title.clone();
            repo.upsert_task(next);
            Ok(ToolResult::ok_text(format!("已修改任务「{title}」")))
        }
        "task_schedule" | "task_set_deadline" => match apply_task_when(repo, args) {
            Ok(text) => Ok(ToolResult::ok_text(text)),
            Err(msg) => Ok(ToolResult::err_text(msg)),
        },
        "task_set_reminder" => match apply_task_reminder(repo, args) {
            Ok(text) => Ok(ToolResult::ok_text(text)),
            Err(msg) => Ok(ToolResult::err_text(msg)),
        },
        "task_move_backlog" => {
            let task = match resolve_task(repo, args) {
                Ok(t) => t,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            let Some(mut next) = repo.get_task(&task.id).cloned() else {
                return Ok(ToolResult::err_text("任务不存在"));
            };
            clear_plan_fields(&mut next);
            next.updated_at = now_ms();
            let title = next.title.clone();
            repo.upsert_task(next);
            Ok(ToolResult::ok_text(format!("已把「{title}」移入待办")))
        }
        "task_add_subtask" => {
            let title = arg_str(args, &["title", "subtaskTitle"]).unwrap_or("");
            if title.is_empty() {
                return Ok(ToolResult::err_text("子任务标题不能为空"));
            }
            let parent = match resolve_task(
                repo,
                &serde_json::json!({
                    "taskId": args.get("parentId").cloned().unwrap_or(Value::Null),
                    "title": args.get("parentTitle").cloned().unwrap_or(Value::Null),
                }),
            ) {
                Ok(t) => t,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            let child =
                create_task_draft(title, Some(&parent.project_id), Some(&parent.id), now_ms());
            let id = child.id.clone();
            let label = child.title.clone();
            repo.upsert_task(child);
            Ok(ToolResult::ok_text(format!(
                "已添加子任务「{label}」({id})"
            )))
        }
        "task_delete" => {
            let task = match resolve_task(repo, args) {
                Ok(t) => t,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            let title = task.title.clone();
            let id = task.id.clone();
            repo.delete_task(&id);
            Ok(ToolResult::ok_text(format!("已删除任务「{title}」")))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
