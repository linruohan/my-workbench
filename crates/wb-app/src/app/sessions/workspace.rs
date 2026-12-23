//! 新会话、工作区切换与会话列表刷新。

use super::super::workspace::{PickedWorkspace, resolve_picked_workspace};
use super::*;

impl WorkbenchApp {
    /// 在当前工作区新开一个并行会话：建独立目录 + 独立 field，然后入池并前置。
    pub(super) fn new_session_in_active_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.workspaces.get(self.active_workspace) else {
            return;
        };
        let sessions_dir = entry.sessions_dir();
        // 用时间戳做目录名；同一秒内重复点击时补序号，保证唯一。
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let mut id = stamp.clone();
        let mut suffix = 1;
        while sessions_dir.join(&id).exists() {
            id = format!("{stamp}_{suffix}");
            suffix += 1;
        }
        self.open_session(self.active_workspace, &id, true, window, cx);
        self.refresh_workspace_sessions();
        cx.notify();
    }

    /// 重新读取当前工作区的归档会话，刷新左栏「工作区」列表。
    pub(in crate::app) fn refresh_workspace_sessions(&mut self) {
        if let Some(entry) = self.workspaces.get_mut(self.active_workspace) {
            entry.reload_sessions();
        }
    }

    /// 新增一个工作区并切换过去；目录已在列表里时直接切换。
    ///
    /// 用户可能选到 `<repo>/.hadron`、`<repo>/.hadron/sessions` 甚至某个会话目录，
    /// 这里统一上溯到仓库根；选中的是会话目录时顺便把该会话恢复出来。
    pub(in crate::app) fn add_workspace(
        &mut self,
        picked: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let PickedWorkspace { root, session_id } = resolve_picked_workspace(picked);
        let index = match self
            .workspaces
            .iter()
            .position(|entry| wb_store::paths_equal(&entry.root, &root))
        {
            Some(index) => index,
            None => {
                self.workspaces.push(WorkspaceEntry::new(root));
                self.workspaces.len() - 1
            }
        };
        // 新增工作区必须立刻落盘：`activate_workspace` 只在「真的切换了下标」时写，
        // 而首次添加时前后下标都是 0，不写的话下次启动就丢了。
        save_workspace_state(&self.workspaces, index);
        self.activate_workspace(index, session_id, window, cx);
    }

    /// 切换活动工作区：换掉 field 根目录并打开默认会话。
    ///
    /// 默认会话 Chamber 同时充当左栏/设置用的壳；`resume` 有值时再打开指定会话。
    /// 首次加入工作区时下标可能仍是 0，只要会话池还是空的也要绑定。
    pub(super) fn activate_workspace(
        &mut self,
        index: usize,
        resume: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut entry) = self.workspaces.get(index).cloned() else {
            return;
        };
        // 只在用户显式切换时重新探一次可达性（
        // 移动硬盘后插、网络盘重连后点一下就能恢复，不用重启应用）。
        if self.workspaces[index].refresh_availability() {
            entry = self.workspaces[index].clone();
        }
        if entry.offline {
            self.state.push_notification(
                wb_domain::NotificationKind::System,
                "工作区不可用",
                &format!(
                    "路径当前不可达：{}\n插上磁盘或恢复网络后再点一次。",
                    entry.root.display()
                ),
                None,
            );
            cx.notify();
            return;
        }
        let workspace_ready = self
            .open_sessions
            .iter()
            .any(|session| session.workspace == index);
        let need_bind = index != self.active_workspace || !workspace_ready;
        if need_bind {
            // 后续 `file://` 链接都相对新工作区解析。
            wb_hadron::app::set_embedded_workspace(&entry.root);
            if index != self.active_workspace {
                self.active_workspace = index;
                // 切工作区时关掉旧工作区的会话池，并停掉对应守护进程，避免多个仓库同时常驻。
                let old_fields: Vec<_> = self
                    .open_sessions
                    .iter()
                    .map(|session| session.field_path.clone())
                    .collect();
                self.open_sessions.clear();
                self.active_session = None;
                for field in old_fields {
                    match wb_hadron::sys::stop_gluon_daemon(&field) {
                        Ok(true) => log::info!("已停止会话守护进程: {}", field.display()),
                        Ok(false) => {}
                        Err(err) => {
                            log::warn!("停止会话守护进程失败 {}: {err}", field.display())
                        }
                    }
                }
            }
            // 新工作区先补默认会话名，再刷新左栏。
            if let Some(entry) = self.workspaces.get_mut(index) {
                entry.ensure_active_name();
            }
            save_workspace_state(&self.workspaces, index);
            self.sync_hadron_workspace_root();
            // 只建一个 chamber：`active` 会话的 field 就是这个工作区的默认 field，
            // 它同时充当左栏/设置用的壳 chamber。
            self.open_session(index, "active", false, window, cx);
        }

        if let Some(session_id) = resume {
            self.open_session(index, &session_id, true, window, cx);
        } else {
            self.set_nav(AppNav::Session, cx);
        }
    }
}
