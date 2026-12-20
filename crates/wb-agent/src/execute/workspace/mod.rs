//! `workspace` 工具族。

use super::*;

mod ext;
mod files;
mod shell;

pub(super) fn handles(name: &str) -> bool {
    files::handles(name) || shell::handles(name) || ext::handles(name)
}

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    if files::handles(name) {
        return files::dispatch(repo, name, args, workspace_root);
    }
    if shell::handles(name) {
        return shell::dispatch(repo, name, args, workspace_root);
    }
    if ext::handles(name) {
        return ext::dispatch(repo, name, args, workspace_root);
    }
    Ok(ToolResult::err_text(format!("未知工具: {name}")))
}
