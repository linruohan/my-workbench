//! `notes` 工具族。残留应用内笔记只读；日常笔记走知识库 Markdown。

use super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "note_list" | "note_create" | "note_get" | "note_search" | "note_update" | "note_delete"
    )
}

fn leftover_notes_readonly() -> ToolResult {
    ToolResult::err_text("快照里的应用内笔记只读。日常笔记请写知识库 Markdown。")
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
                "（无残留应用内笔记）".into()
            } else {
                lines.join("\n")
            }))
        }
        "note_create" | "note_update" | "note_delete" => Ok(leftover_notes_readonly()),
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
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
