//! `notes` 工具族。

use super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "note_list" | "note_create" | "note_get" | "note_search" | "note_update" | "note_delete"
    )
}

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    _workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "note_list" => {
            let notes = repo.list_notes();
            let lines: Vec<_> = notes
                .iter()
                .map(|n| format!("- {} ({})", n.title, n.id))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无笔记）".into()
            } else {
                lines.join("\n")
            }))
        }
        "note_create" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名笔记");
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let n = repo.create_note(title, body);
            Ok(ToolResult::ok_text(format!(
                "已创建笔记 {} · {}",
                n.id, n.title
            )))
        }
        "note_get" => {
            let note = match resolve_note(repo, args) {
                Ok(n) => n,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            Ok(ToolResult::ok_text(format!(
                "{} ({})\n{}",
                note.title, note.id, note.body_md
            )))
        }
        "note_search" => {
            let q = arg_str(args, &["query"]).unwrap_or("").to_lowercase();
            if q.is_empty() {
                return Ok(ToolResult::err_text("请提供搜索词"));
            }
            let lines: Vec<_> = repo
                .list_notes()
                .into_iter()
                .filter(|n| {
                    n.title.to_lowercase().contains(&q) || n.body_md.to_lowercase().contains(&q)
                })
                .map(|n| format!("- {} ({})", n.title, n.id))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无匹配笔记）".into()
            } else {
                lines.join("\n")
            }))
        }
        "note_update" => {
            let note = match resolve_note(repo, args) {
                Ok(n) => n,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            let Some(mut next) = repo.get_note(&note.id).cloned() else {
                return Ok(ToolResult::err_text("笔记不存在"));
            };
            if let Some(title) = arg_str(args, &["title"]) {
                if args.get("noteId").is_some() || args.get("id").is_some() {
                    next.title = title.to_string();
                }
            }
            if let Some(body) = args
                .get("body")
                .or_else(|| args.get("bodyMd"))
                .and_then(|v| v.as_str())
            {
                next.body_md = body.to_string();
            }
            next.updated_at = now_ms();
            let title = next.title.clone();
            repo.upsert_note(next);
            Ok(ToolResult::ok_text(format!("已更新笔记「{title}」")))
        }
        "note_delete" => {
            let note = match resolve_note(repo, args) {
                Ok(n) => n,
                Err(msg) => return Ok(ToolResult::err_text(msg)),
            };
            let title = note.title.clone();
            repo.delete_note(&note.id);
            Ok(ToolResult::ok_text(format!("已删除笔记「{title}」")))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
