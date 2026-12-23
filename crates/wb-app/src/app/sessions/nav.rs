//! 左栏导航动作与会话归档。

use super::*;
use crate::state::AppNav;

impl WorkbenchApp {
    /// 处理 hadron 左侧栏回传的导航点击。
    ///
    /// chamber 仍回传字符串 id；这里立刻解析成 [`crate::app::nav::WorkbenchNavAction`]。
    pub(crate) fn handle_workbench_nav(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = crate::app::nav::WorkbenchNavAction::parse(id, self.active_workspace)
        else {
            return;
        };
        match action {
            crate::app::nav::WorkbenchNavAction::NewProject => {
                self.tasks
                    .update(cx, |tasks, cx| tasks.open_project_dialog(window, cx));
            }
            crate::app::nav::WorkbenchNavAction::View(AppNav::Settings) => {
                // 打开设置会把磁盘配置同步进所有 Chamber。点击来自 Chamber 自己的
                // 导航回调时，必须等这次借用返回后再 `chamber.update`。
                cx.defer_in(window, |this, _, cx| {
                    this.set_nav(AppNav::Settings, cx);
                });
            }
            crate::app::nav::WorkbenchNavAction::AddWorkspace => {
                // 目录选择回调拿不到 window，先存下结果，等渲染时再延后激活。
                crate::views::prompt_directory(cx, |this, picked, cx| {
                    if picked.is_some() {
                        this.pending_workspace_root = picked;
                        cx.notify();
                    }
                });
            }
            crate::app::nav::WorkbenchNavAction::ArchiveToggle => {
                if let Some(entry) = self.workspaces.get_mut(self.active_workspace) {
                    entry.archived_open = !entry.archived_open;
                }
                cx.notify();
            }
            crate::app::nav::WorkbenchNavAction::Project(project_id) => {
                self.state.with_mut(|s| {
                    s.nav = AppNav::Projects;
                    s.active_project_id = Some(project_id);
                    s.active_tag_id = None;
                });
                self.state.remember_session();
                cx.notify();
            }
            crate::app::nav::WorkbenchNavAction::View(nav) => {
                self.set_nav(nav, cx);
            }
            action if action.needs_defer() => {
                // 会话 / 工作区动作都要操作 chamber，统一延后到下一帧执行，
                // 避免在 chamber 自己的点击回调里对同一个 Entity 重入借用。
                cx.defer_in(window, move |this, window, cx| {
                    this.apply_workspace_action(action, window, cx);
                });
            }
            _ => {}
        }
    }

    /// 执行会话 / 工作区类导航动作。
    ///
    /// 只由 [`Self::handle_workbench_nav`] 通过 `cx.defer_in` 调用，保证此时
    /// chamber 的点击回调已经返回，可以安全地 `update` 它。
    pub(super) fn apply_workspace_action(
        &mut self,
        action: crate::app::nav::WorkbenchNavAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 没有工作区时所有会话动作都无处落地（chamber 只是空壳）。
        if self.workspaces.is_empty() {
            return;
        }
        match action {
            crate::app::nav::WorkbenchNavAction::NewSession => {
                self.new_session_in_active_workspace(window, cx);
            }
            crate::app::nav::WorkbenchNavAction::NewSessionIn(index) => {
                if index >= self.workspaces.len() {
                    return;
                }
                // 不可达的工作区不新开会话：那会在未挂载的路径上建目录。
                if self.workspaces[index].offline {
                    return;
                }
                if index != self.active_workspace {
                    self.activate_workspace(index, None, window, cx);
                }
                self.new_session_in_active_workspace(window, cx);
            }
            crate::app::nav::WorkbenchNavAction::RenameSession {
                workspace,
                session_id,
            } => {
                self.open_session_rename(workspace, session_id, window, cx);
            }
            crate::app::nav::WorkbenchNavAction::ArchiveSession {
                workspace,
                session_id,
            } => {
                self.set_session_archived_from_nav(workspace, session_id, true, cx);
            }
            crate::app::nav::WorkbenchNavAction::UnarchiveSession {
                workspace,
                session_id,
            } => {
                self.set_session_archived_from_nav(workspace, session_id, false, cx);
            }
            crate::app::nav::WorkbenchNavAction::DeleteSession {
                workspace,
                session_id,
            } => {
                if workspace >= self.workspaces.len() || session_id == "active" {
                    return;
                }
                self.close_session_if_open(workspace, &session_id, cx);
                if let Some(entry) = self.workspaces.get_mut(workspace) {
                    entry.delete_session(&session_id);
                }
                cx.notify();
            }
            crate::app::nav::WorkbenchNavAction::CloseSession {
                workspace,
                session_id,
            } => {
                if workspace >= self.workspaces.len() || session_id == "active" {
                    return;
                }
                self.close_session_if_open(workspace, &session_id, cx);
            }
            crate::app::nav::WorkbenchNavAction::Workspace(index) => {
                self.activate_workspace(index, None, window, cx);
            }
            crate::app::nav::WorkbenchNavAction::Session {
                workspace,
                session_id,
            } => {
                if workspace != self.active_workspace {
                    // 跨工作区：先切工作区，再在新工作区里打开目标会话。
                    self.activate_workspace(workspace, Some(session_id), window, cx);
                    return;
                }
                // 同一工作区：已打开就前置，没打开就并行新开一个。
                self.open_session(workspace, &session_id, true, window, cx);
            }
            _ => {}
        }
    }

    pub(super) fn set_session_archived_from_nav(
        &mut self,
        workspace: usize,
        session_id: String,
        archived: bool,
        cx: &mut Context<Self>,
    ) {
        if workspace >= self.workspaces.len() || session_id == "active" {
            return;
        }
        if archived {
            self.close_session_if_open(workspace, &session_id, cx);
        }
        if let Some(entry) = self.workspaces.get_mut(workspace) {
            // 先刷新列表：`archived_snapshot` 的旧态回退靠当前会话目录集合。
            entry.reload_sessions();
            if let Err(err) = entry.set_session_archived(&session_id, archived) {
                log::warn!("更新会话归档失败 {session_id}: {err}");
            }
        }
        cx.notify();
    }
}
