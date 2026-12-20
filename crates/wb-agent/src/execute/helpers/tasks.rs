//! 任务、笔记解析与详情文案。

use super::*;

pub(in crate::execute) fn resolve_task(
    repo: &MemoryWorkbenchRepository,
    args: &Value,
) -> Result<Task, String> {
    if let Some(id) = arg_str(args, &["taskId", "id"]) {
        return repo
            .get_task(id)
            .cloned()
            .ok_or_else(|| format!("找不到任务 {id}"));
    }
    let title = arg_str(args, &["title"]).ok_or("需要 taskId 或 title")?;
    repo.list_tasks()
        .into_iter()
        .find(|t| t.title == title)
        .ok_or_else(|| format!("找不到任务「{title}」"))
}

pub(in crate::execute) fn resolve_note(
    repo: &MemoryWorkbenchRepository,
    args: &Value,
) -> Result<wb_domain::Note, String> {
    if let Some(id) = arg_str(args, &["noteId", "id"]) {
        return repo
            .get_note(id)
            .cloned()
            .ok_or_else(|| format!("找不到笔记 {id}"));
    }
    let title = arg_str(args, &["title"]).ok_or("需要 noteId 或 title")?;
    repo.list_notes()
        .into_iter()
        .find(|n| n.title == title)
        .ok_or_else(|| format!("找不到笔记「{title}」"))
}

pub(in crate::execute) fn format_task_detail(task: &Task) -> String {
    format!(
        "id: {}\ntitle: {}\nproject: {}\ndone: {}\ndueDay: {:?}\ndueWithTime: {:?}\ndeadlineDay: {:?}\nremindAt: {:?}\ndeadlineRemindAt: {:?}\nnotes: {}",
        task.id,
        task.title,
        task.project_id,
        task.is_done,
        task.due_day,
        task.due_with_time,
        task.deadline_day,
        task.remind_at,
        task.deadline_remind_at,
        task.notes
    )
}

pub(in crate::execute) fn create_task_from_phrase(
    repo: &mut MemoryWorkbenchRepository,
    phrase: &str,
    project_id: Option<&str>,
) -> Task {
    let mut parsed = parse_quick_capture(phrase, now_ms(), None);
    if parsed.remind_option == ReminderOptionId::None
        && let Ok(prefs) = load_prefs()
        && let Some(option) = ReminderOptionId::parse(&prefs.general.default_remind)
    {
        if parsed.remind_at.is_none()
            && let Some(due) = parsed.due_with_time
        {
            parsed.remind_at = shift_remind_at(due, option);
        }
        if parsed.deadline_remind_at.is_none()
            && let Some(due) = parsed.deadline_with_time
        {
            parsed.deadline_remind_at = shift_remind_at(due, option);
        }
    }
    let project = if let Some(id) = project_id {
        id.to_string()
    } else if let Some(name) = parsed.project_title.clone() {
        repo.list_projects()
            .into_iter()
            .find(|project| project.title == name)
            .map(|project| project.id)
            .unwrap_or_else(|| repo.create_project(&name).id)
    } else {
        wb_domain::INBOX_PROJECT_ID.to_string()
    };
    let mut task = repo.create_task(&parsed.title, Some(&project));
    apply_schedule_patch(
        &mut task,
        &SchedulePatch {
            due_day: Some(parsed.due_day),
            due_with_time: Some(parsed.due_with_time),
            deadline_day: Some(parsed.deadline_day),
            deadline_with_time: Some(parsed.deadline_with_time),
            remind_at: Some(parsed.remind_at),
            deadline_remind_at: Some(parsed.deadline_remind_at),
        },
    );
    repo.upsert_task(task.clone());
    task
}
