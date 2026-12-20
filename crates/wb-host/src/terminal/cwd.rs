//! Agent 会话工作目录。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Session working directory override for agent file/shell tools.
static AGENT_CWD: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

fn agent_cwd_slot() -> &'static Mutex<Option<PathBuf>> {
    AGENT_CWD.get_or_init(|| Mutex::new(None))
}

pub fn get_agent_cwd() -> Option<PathBuf> {
    agent_cwd_slot().lock().unwrap().clone()
}

pub fn set_agent_cwd(path: Option<PathBuf>) {
    *agent_cwd_slot().lock().unwrap() = path;
}

fn path_under(path: &Path, root: &Path) -> bool {
    match (path.canonicalize(), root.canonicalize()) {
        (Ok(p), Ok(r)) => p.starts_with(r),
        _ => path.starts_with(root),
    }
}

/// Resolve session cwd. If an override exists but is missing or outside `workspace_root`,
/// it is ignored (and cleared when missing) so callers fall back to the workspace.
pub fn resolve_agent_cwd(workspace_root: Option<&str>) -> Option<PathBuf> {
    if let Some(cwd) = get_agent_cwd() {
        if !cwd.is_dir() {
            set_agent_cwd(None);
        } else if let Some(ws) = workspace_root {
            if path_under(&cwd, Path::new(ws)) {
                return Some(cwd);
            }
        } else {
            return Some(cwd);
        }
    }
    workspace_root.map(PathBuf::from)
}
