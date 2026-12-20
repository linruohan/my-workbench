//! 任务排期、提醒与标签。

use super::*;

pub(in crate::execute) fn reminder_targets_deadline(args: &Value) -> bool {
    arg_str(args, &["target", "remindTarget"])
        .map(|raw| raw.to_ascii_lowercase())
        .is_some_and(|raw| matches!(raw.as_str(), "deadline" | "截止" | "截止提醒"))
}

pub(in crate::execute) fn parse_remind(raw: &str) -> Option<ReminderOptionId> {
    match raw.to_ascii_lowercase().as_str() {
        "none" | "off" | "不提醒" => Some(ReminderOptionId::None),
        "at_start" | "atstart" | "到点" | "到点提醒" => Some(ReminderOptionId::AtStart),
        "m5" | "5" | "5m" | "提前5分钟" | "提前 5 分钟" => Some(ReminderOptionId::M5),
        "m10" | "10" | "10m" | "提前10分钟" | "提前 10 分钟" => Some(ReminderOptionId::M10),
        "m15" | "15" | "15m" | "提前15分钟" | "提前 15 分钟" => Some(ReminderOptionId::M15),
        "m30" | "30" | "30m" => Some(ReminderOptionId::M30),
        "h1" | "60" | "1h" | "提前1小时" | "提前 1 小时" => Some(ReminderOptionId::H1),
        _ => None,
    }
}

pub(in crate::execute) fn apply_task_when(
    repo: &mut MemoryWorkbenchRepository,
    args: &Value,
) -> Result<String, String> {
    let task = resolve_task(repo, args)?;
    let due_ms = args.get("dueWithTime").and_then(|v| v.as_i64());
    let due_day = arg_str(args, &["dueDay"]);
    let deadline_ms = args.get("deadlineWithTime").and_then(|v| v.as_i64());
    let deadline_day = arg_str(args, &["deadlineDay"]);
    let remind = arg_str(args, &["remindOption"]).and_then(parse_remind);
    let mut timed = due_ms;
    if timed.is_none() {
        if let (Some(day), Some(opt)) = (due_day, remind) {
            if opt != ReminderOptionId::None {
                timed = at_local_time(day, 9, 0);
            }
        }
    }
    let mut patch = SchedulePatch::default();
    if let Some(ms) = timed {
        patch.due_with_time = Some(Some(ms));
    } else if let Some(day) = due_day {
        patch.due_day = Some(Some(day.to_string()));
    }
    if let Some(ms) = deadline_ms {
        patch.deadline_with_time = Some(Some(ms));
    } else if let Some(day) = deadline_day {
        patch.deadline_day = Some(Some(day.to_string()));
    }
    if let Some(opt) = remind {
        if opt == ReminderOptionId::None {
            patch.remind_at = Some(None);
        } else if let Some(ms) = timed {
            patch.remind_at = Some(shift_remind_at(ms, opt));
        } else if let Some(ms) = deadline_ms {
            patch.deadline_remind_at = Some(shift_remind_at(ms, opt));
        }
    }
    let Some(mut next) = repo.get_task(&task.id).cloned() else {
        return Err("任务不存在".into());
    };
    apply_schedule_patch(&mut next, &patch);
    next.updated_at = now_ms();
    let title = next.title.clone();
    repo.upsert_task(next);
    Ok(format!("已更新「{title}」的时间"))
}

pub(in crate::execute) fn apply_task_reminder(
    repo: &mut MemoryWorkbenchRepository,
    args: &Value,
) -> Result<String, String> {
    let task = resolve_task(repo, args)?;
    let Some(mut next) = repo.get_task(&task.id).cloned() else {
        return Err("任务不存在".into());
    };
    let deadline_side = reminder_targets_deadline(args);
    let mut patch = SchedulePatch::default();
    if let Some(explicit) = args.get("deadlineRemindAt").and_then(|v| v.as_i64()) {
        patch.deadline_remind_at = Some(Some(explicit));
    } else if let Some(explicit) = args.get("remindAt").and_then(|v| v.as_i64()) {
        if deadline_side {
            patch.deadline_remind_at = Some(Some(explicit));
        } else {
            patch.remind_at = Some(Some(explicit));
        }
    } else if let Some(opt) = arg_str(args, &["remindOption"]).and_then(parse_remind) {
        if deadline_side || next.due_with_time.is_none() {
            if opt == ReminderOptionId::None {
                patch.deadline_remind_at = Some(None);
            } else if let Some(due) = next.deadline_with_time {
                patch.deadline_remind_at = Some(shift_remind_at(due, opt));
            } else if !deadline_side {
                return Err("任务没有计划时刻，无法按提前量设置提醒".into());
            } else {
                return Err("任务没有截止时刻，无法设置截止提醒".into());
            }
        } else if opt == ReminderOptionId::None {
            patch.remind_at = Some(None);
        } else if let Some(due) = next.due_with_time {
            patch.remind_at = Some(shift_remind_at(due, opt));
        } else {
            return Err("任务没有计划时刻，无法按提前量设置提醒".into());
        }
    } else {
        return Err("需要 remindAt、deadlineRemindAt 或 remindOption".into());
    }
    apply_schedule_patch(&mut next, &patch);
    next.updated_at = now_ms();
    let title = next.title.clone();
    repo.upsert_task(next);
    Ok(format!("已更新「{title}」的提醒"))
}

pub(in crate::execute) fn assign_tag(
    repo: &mut MemoryWorkbenchRepository,
    args: &Value,
) -> Result<String, String> {
    let task = resolve_task(repo, args)?;
    let tag = if let Some(id) = arg_str(args, &["tagId"]) {
        repo.list_tags()
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| "标签不存在".to_string())?
    } else if let Some(title) = arg_str(args, &["tagTitle", "title"]) {
        if let Some(existing) = repo.list_tags().into_iter().find(|t| t.title == title) {
            existing
        } else {
            repo.create_tag(title)
        }
    } else {
        return Err("请提供标签".into());
    };
    repo.add_tag_to_task(&task.id, &tag.id);
    Ok(format!("已为「{}」加上标签「{}」", task.title, tag.title))
}
