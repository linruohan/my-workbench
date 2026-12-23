//! 左栏导航 id 解析：chamber 仍回传字符串，宿主立刻收成类型化动作。

use crate::state::AppNav;

/// 工作台左栏点击对应的动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WorkbenchNavAction {
    View(AppNav),
    Project(String),
    NewProject,
    AddWorkspace,
    ArchiveToggle,
    NewSession,
    NewSessionIn(usize),
    Workspace(usize),
    Session {
        workspace: usize,
        session_id: String,
    },
    RenameSession {
        workspace: usize,
        session_id: String,
    },
    ArchiveSession {
        workspace: usize,
        session_id: String,
    },
    UnarchiveSession {
        workspace: usize,
        session_id: String,
    },
    DeleteSession {
        workspace: usize,
        session_id: String,
    },
    CloseSession {
        workspace: usize,
        session_id: String,
    },
}

impl WorkbenchNavAction {
    /// 解析 chamber / 空态按钮回传的导航 id。
    ///
    /// 会话类 id 缺工作区下标时回落到 `active_workspace`；下标解析失败也按
    /// 当前工作区处理，与旧字符串分支同一口径。无法识别的 id 返回 `None`。
    pub(super) fn parse(id: &str, active_workspace: usize) -> Option<Self> {
        match id {
            "new-project" => return Some(Self::NewProject),
            "add-workspace" => return Some(Self::AddWorkspace),
            "archive-toggle-active" => return Some(Self::ArchiveToggle),
            "new-session" => return Some(Self::NewSession),
            _ => {}
        }
        if let Some(raw) = id.strip_prefix("new-session:") {
            return raw.parse().ok().map(Self::NewSessionIn);
        }
        if let Some(raw) = id.strip_prefix("workspace:") {
            return raw.parse().ok().map(Self::Workspace);
        }
        if let Some(rest) = id.strip_prefix("session:") {
            let (workspace, session_id) = split_workspace_session(rest, active_workspace);
            return Some(Self::Session {
                workspace,
                session_id,
            });
        }
        if let Some(rest) = id.strip_prefix("rename-session:") {
            let (workspace, session_id) = split_workspace_session(rest, active_workspace);
            return Some(Self::RenameSession {
                workspace,
                session_id,
            });
        }
        if let Some(rest) = id.strip_prefix("archive-session:") {
            let (workspace, session_id) = split_workspace_session(rest, active_workspace);
            return Some(Self::ArchiveSession {
                workspace,
                session_id,
            });
        }
        if let Some(rest) = id.strip_prefix("unarchive-session:") {
            let (workspace, session_id) = split_workspace_session(rest, active_workspace);
            return Some(Self::UnarchiveSession {
                workspace,
                session_id,
            });
        }
        if let Some(rest) = id.strip_prefix("delete-session:") {
            let (workspace, session_id) = split_workspace_session(rest, active_workspace);
            return Some(Self::DeleteSession {
                workspace,
                session_id,
            });
        }
        if let Some(rest) = id.strip_prefix("close-session:") {
            let (workspace, session_id) = split_workspace_session(rest, active_workspace);
            return Some(Self::CloseSession {
                workspace,
                session_id,
            });
        }
        if let Some(project_id) = id.strip_prefix("project:") {
            return Some(Self::Project(project_id.to_string()));
        }
        AppNav::from_view_id(id).map(Self::View)
    }

    /// 会话 / 工作区动作要碰 chamber，必须延后到点击回调返回之后。
    /// 打开设置也会同步所有 Chamber，同样不能在 Chamber 点击回调里立刻执行。
    pub(super) fn needs_defer(&self) -> bool {
        matches!(
            self,
            Self::View(AppNav::Settings)
                | Self::NewSession
                | Self::NewSessionIn(_)
                | Self::Workspace(_)
                | Self::Session { .. }
                | Self::RenameSession { .. }
                | Self::ArchiveSession { .. }
                | Self::UnarchiveSession { .. }
                | Self::DeleteSession { .. }
                | Self::CloseSession { .. }
        )
    }
}

fn split_workspace_session(rest: &str, active_workspace: usize) -> (usize, String) {
    match rest.split_once(':') {
        Some((index, session_id)) => (
            index.parse().unwrap_or(active_workspace),
            session_id.to_string(),
        ),
        None => (active_workspace, rest.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::WorkbenchNavAction;
    use crate::state::AppNav;

    #[test]
    fn parses_view_project_and_session_ids() {
        assert_eq!(
            WorkbenchNavAction::parse("today", 0),
            Some(WorkbenchNavAction::View(AppNav::Today))
        );
        assert_eq!(AppNav::from_view_id("agent"), Some(AppNav::Session));
        assert_eq!(AppNav::from_view_id("session"), Some(AppNav::Session));
        assert_eq!(AppNav::Session.id(), "session");
        assert_eq!(
            WorkbenchNavAction::parse("project:inbox", 1),
            Some(WorkbenchNavAction::Project("inbox".into()))
        );
        assert_eq!(
            WorkbenchNavAction::parse("session:2:active", 0),
            Some(WorkbenchNavAction::Session {
                workspace: 2,
                session_id: "active".into(),
            })
        );
        assert_eq!(
            WorkbenchNavAction::parse("rename-session:abc", 3),
            Some(WorkbenchNavAction::RenameSession {
                workspace: 3,
                session_id: "abc".into(),
            })
        );
        assert_eq!(
            WorkbenchNavAction::parse("close-session:1:sess-a", 0),
            Some(WorkbenchNavAction::CloseSession {
                workspace: 1,
                session_id: "sess-a".into(),
            })
        );
        assert!(
            WorkbenchNavAction::parse("close-session:1:sess-a", 0)
                .is_some_and(|action| action.needs_defer())
        );
        assert_eq!(WorkbenchNavAction::parse("workspace:x", 0), None);
        assert!(
            WorkbenchNavAction::parse("new-session:1", 0)
                .is_some_and(|action| action.needs_defer())
        );
        assert!(
            WorkbenchNavAction::parse("settings", 0).is_some_and(|action| action.needs_defer())
        );
        assert!(!WorkbenchNavAction::parse("today", 0).is_some_and(|action| action.needs_defer()));
    }
}
