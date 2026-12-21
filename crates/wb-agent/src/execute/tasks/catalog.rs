//! 项目、标签与计时工具。

use super::super::*;

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
) -> Result<ToolResult> {
    match name {
        "project_list" => {
            let lines: Vec<_> = repo
                .list_projects()
                .into_iter()
                .filter(|p| !p.is_archived)
                .map(|p| format!("- {} ({})", p.title, p.id))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无项目）".into()
            } else {
                lines.join("\n")
            }))
        }
        "project_create" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名项目");
            let p = repo.create_project(title);
            Ok(ToolResult::ok_text(format!(
                "已创建项目 {} · {}",
                p.id, p.title
            )))
        }
        "project_archive" => {
            let archived = args
                .get("archived")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let project = if let Some(id) = arg_str(args, &["projectId", "id"]) {
                repo.list_projects().into_iter().find(|p| p.id == id)
            } else if let Some(title) = arg_str(args, &["title"]) {
                repo.list_projects().into_iter().find(|p| p.title == title)
            } else {
                None
            };
            let Some(project) = project else {
                return Ok(ToolResult::err_text("项目不存在"));
            };
            match repo.set_project_archived(&project.id, archived) {
                Some(p) => Ok(ToolResult::ok_text(format!(
                    "已{}项目「{}」",
                    if archived { "归档" } else { "恢复" },
                    p.title
                ))),
                None => Ok(ToolResult::err_text("收件箱不能归档")),
            }
        }
        "tag_list" => {
            let lines: Vec<_> = repo
                .list_tags()
                .into_iter()
                .map(|t| format!("- #{} ({})", t.title, t.id))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无标签）".into()
            } else {
                lines.join("\n")
            }))
        }
        "tag_create" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名");
            let t = repo.create_tag(title);
            Ok(ToolResult::ok_text(format!(
                "已创建标签 #{} · {}",
                t.title, t.id
            )))
        }
        "tag_add" => {
            let task_id = args
                .get("taskId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 taskId"))?;
            let tag_id = args
                .get("tagId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 tagId"))?;
            if repo.get_task(task_id).is_none() {
                return Ok(ToolResult::err_text("任务不存在"));
            }
            if !repo.list_tags().iter().any(|t| t.id == tag_id) {
                return Ok(ToolResult::err_text("标签不存在"));
            }
            repo.add_tag_to_task(task_id, tag_id);
            Ok(ToolResult::ok_text(format!(
                "已将标签 {tag_id} 加到任务 {task_id}"
            )))
        }
        "tag_assign" => match assign_tag(repo, args) {
            Ok(text) => Ok(ToolResult::ok_text(text)),
            Err(msg) => Ok(ToolResult::err_text(msg)),
        },
        "timer_start" => match start_tool_timer(repo, args) {
            Ok(text) => Ok(ToolResult::ok_text(text)),
            Err(msg) => Ok(ToolResult::err_text(msg)),
        },
        "timer_stop" => match stop_tool_timer(repo) {
            Ok(text) => Ok(ToolResult::ok_text(text)),
            Err(msg) => Ok(ToolResult::err_text(msg)),
        },
        "timer_status" => {
            let id = args
                .get("taskId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 taskId"))?;
            match repo.get_task(id) {
                Some(t) => {
                    let today = format_local_day(now_ms());
                    let today_ms = t.time_spent_on_day.get(&today).copied().unwrap_or(0);
                    let running = if running_timer_task_id().as_deref() == Some(t.id.as_str()) {
                        " · 正在计时"
                    } else {
                        ""
                    };
                    Ok(ToolResult::ok_text(format!(
                        "{} · 合计 {}ms · 今日 {}ms{running}",
                        t.title, t.time_spent, today_ms
                    )))
                }
                None => Ok(ToolResult::err_text("任务不存在")),
            }
        }
        "timer_add" => {
            let id = args
                .get("taskId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 taskId"))?;
            let ms = args
                .get("elapsedMs")
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    args.get("minutes")
                        .and_then(|v| v.as_i64())
                        .map(|m| m * 60_000)
                })
                .unwrap_or(0);
            if ms <= 0 {
                return Ok(ToolResult::err_text("elapsedMs / minutes 须为正数"));
            }
            let Some(mut task) = repo.get_task(id).cloned() else {
                return Ok(ToolResult::err_text("任务不存在"));
            };
            let now = now_ms();
            let day = format_local_day(now);
            settle_timer_segment(&mut task, &day, ms, now);
            let title = task.title.clone();
            let spent = task.time_spent;
            repo.upsert_task(task);
            Ok(ToolResult::ok_text(format!(
                "已为「{title}」记入 {ms}ms · 合计 {spent}ms"
            )))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
