//! `schedule` 工具族。

use super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "notification_list"
            | "notification_create"
            | "notification_dismiss"
            | "notification_snooze"
            | "schedule_list"
            | "schedule_view"
            | "schedule_create"
            | "schedule_edit"
            | "schedule_enable"
            | "schedule_delete"
    )
}

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    _workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "notification_list" => {
            let notes = repo.list_notifications();
            let lines: Vec<_> = notes
                .iter()
                .take(20)
                .map(|n| format!("- {} · {}", n.title, n.body))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无通知）".into()
            } else {
                lines.join("\n")
            }))
        }
        "notification_create" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("通知")
                .trim();
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let kind = match args
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("agent")
                .to_lowercase()
                .as_str()
            {
                "task" | "task_remind" => NotificationKind::TaskRemind,
                "deadline" | "deadline_remind" => NotificationKind::DeadlineRemind,
                "event" | "event_remind" => NotificationKind::EventRemind,
                "system" => NotificationKind::System,
                _ => NotificationKind::Agent,
            };
            let n = repo.push_notification(kind, title, body, None);
            let _ = wb_host::show_system_notification(title, body);
            Ok(ToolResult::ok_text(format!(
                "已创建通知 {} · {}",
                n.id, n.title
            )))
        }
        "notification_dismiss" => {
            let id = arg_str(args, &["notificationId", "id"]).unwrap_or("");
            if id.is_empty() {
                return Ok(ToolResult::err_text("需要 notificationId"));
            }
            repo.dismiss_notification(id);
            Ok(ToolResult::ok_text("已关闭通知"))
        }
        "notification_snooze" => {
            let id = arg_str(args, &["notificationId", "id"]).unwrap_or("");
            if id.is_empty() {
                return Ok(ToolResult::err_text("需要 notificationId"));
            }
            let minutes = args.get("minutes").and_then(|v| v.as_i64()).unwrap_or(10);
            repo.snooze_notification(id, now_ms() + minutes * 60_000);
            Ok(ToolResult::ok_text(format!("已推迟通知 {minutes} 分钟")))
        }
        "schedule_list" => {
            let tasks = repo.list_timed_tasks();
            let lines: Vec<_> = tasks
                .iter()
                .map(|t| {
                    format!(
                        "- {} [{}] next={:?} ({})",
                        t.title,
                        if t.enabled { "on" } else { "off" },
                        t.next_run_at,
                        t.id
                    )
                })
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无定时任务）".into()
            } else {
                lines.join("\n")
            }))
        }
        "schedule_view" => {
            let id = args
                .get("scheduleId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 scheduleId"))?;
            match repo.get_timed_task(id) {
                Some(t) => Ok(ToolResult::ok_text(format!(
                    "id: {}\ntitle: {}\nenabled: {}\ncommand: {}\nnext_run_at: {:?}\nlast_run_at: {:?}\nschedule: {}",
                    t.id,
                    t.title,
                    t.enabled,
                    t.command,
                    t.next_run_at,
                    t.last_run_at,
                    t.schedule
                        .as_ref()
                        .map(|s| format!("{s:?}"))
                        .unwrap_or_else(|| "（无）".into())
                ))),
                None => Ok(ToolResult::err_text("定时任务不存在")),
            }
        }
        "schedule_create" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("定时任务");
            let command = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let at_time = args
                .get("atTime")
                .or_else(|| args.get("at_time"))
                .and_then(|v| v.as_str())
                .unwrap_or("09:00");
            let schedule = if let Some(every) = args.get("every").and_then(|v| v.as_i64()) {
                let unit = match args
                    .get("unit")
                    .and_then(|v| v.as_str())
                    .unwrap_or("day")
                    .to_lowercase()
                    .as_str()
                {
                    "minute" | "分钟" => TimedIntervalUnit::Minute,
                    "hour" | "小时" => TimedIntervalUnit::Hour,
                    "week" | "周" => TimedIntervalUnit::Week,
                    "month" | "月" | "个月" => TimedIntervalUnit::Month,
                    "year" | "年" => TimedIntervalUnit::Year,
                    _ => TimedIntervalUnit::Day,
                };
                make_custom_schedule(every, unit, at_time)
            } else {
                let preset = match args
                    .get("preset")
                    .and_then(|v| v.as_str())
                    .unwrap_or("daily")
                    .to_lowercase()
                    .as_str()
                {
                    "hourly" | "每小时" => TimedSchedulePreset::Hourly,
                    "weekdays" | "工作日" | "每工作日" => TimedSchedulePreset::Weekdays,
                    "weekly" | "每周" => TimedSchedulePreset::Weekly,
                    "monthly" | "每月" => TimedSchedulePreset::Monthly,
                    _ => TimedSchedulePreset::Daily,
                };
                make_preset_schedule(preset, at_time)
            };
            let task =
                create_timed_task_draft(Some(title), Some(command), Some(schedule), now_ms());
            let id = task.id.clone();
            let label = task.title.clone();
            repo.upsert_timed_task(task);
            Ok(ToolResult::ok_text(format!(
                "已创建定时任务 {id} · {label}"
            )))
        }
        "schedule_edit" => {
            let id = args
                .get("scheduleId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 scheduleId"))?;
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("update")
                .to_lowercase();
            if action == "delete" {
                if repo.get_timed_task(id).is_none() {
                    return Ok(ToolResult::err_text("定时任务不存在"));
                }
                repo.delete_timed_task(id);
                return Ok(ToolResult::ok_text(format!("已删除定时任务 {id}")));
            }
            let Some(mut task) = repo.get_timed_task(id).cloned() else {
                return Ok(ToolResult::err_text("定时任务不存在"));
            };
            if let Some(title) = args.get("title").and_then(|v| v.as_str()) {
                if !title.trim().is_empty() {
                    task.title = title.trim().to_string();
                }
            }
            if let Some(command) = args.get("command").and_then(|v| v.as_str()) {
                task.command = command.to_string();
            }
            if let Some(enabled) = args.get("enabled").and_then(|v| v.as_bool()) {
                task.enabled = enabled;
            }
            task.updated_at = now_ms();
            let title = task.title.clone();
            repo.upsert_timed_task(task);
            Ok(ToolResult::ok_text(format!("已更新定时任务：{title}")))
        }
        "schedule_enable" => {
            let id = args
                .get("scheduleId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 scheduleId"))?;
            let enabled = args
                .get("enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let Some(mut task) = repo.get_timed_task(id).cloned() else {
                return Ok(ToolResult::err_text("定时任务不存在"));
            };
            task.enabled = enabled;
            let title = task.title.clone();
            repo.upsert_timed_task(task);
            Ok(ToolResult::ok_text(format!(
                "已{}：{title}",
                if enabled { "启用" } else { "停用" }
            )))
        }
        "schedule_delete" => {
            let id = args
                .get("scheduleId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 scheduleId"))?;
            if repo.get_timed_task(id).is_none() {
                return Ok(ToolResult::err_text("定时任务不存在"));
            }
            repo.delete_timed_task(id);
            Ok(ToolResult::ok_text(format!("已删除定时任务 {id}")))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
