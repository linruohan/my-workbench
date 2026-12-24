//! 会话重命名弹窗。

use super::*;

impl WorkbenchApp {
    /// 打开会话重命名弹窗；`session_id == "active"` 表示当前活动会话。
    pub(super) fn open_session_rename(
        &mut self,
        index: usize,
        session_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.workspaces.get(index) else {
            return;
        };
        let current = if session_id == "active" {
            entry.active_label.clone()
        } else {
            entry
                .sessions
                .iter()
                .find(|session| session.id == session_id)
                .map(|session| session.label.clone())
                .unwrap_or_default()
        };
        let target = crate::rename_dialog::RenameTarget {
            workspace: index,
            session_id,
        };
        let host = cx.weak_entity();
        let dialog =
            cx.new(|cx| crate::rename_dialog::RenameDialog::new(host, target, current, window, cx));
        dialog.update(cx, |dialog, cx| dialog.focus(window, cx));
        self.rename = Some(dialog);
        cx.notify();
    }

    /// 关闭重命名弹窗（取消或保存后）。
    pub(crate) fn close_session_rename(&mut self, cx: &mut Context<Self>) {
        self.rename = None;
        cx.notify();
    }

    /// 把新名字写进对应会话的 field，然后刷新左栏并关闭弹窗。
    pub(crate) fn apply_session_rename(
        &mut self,
        target: &crate::rename_dialog::RenameTarget,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.workspaces.get_mut(target.workspace) else {
            self.rename = None;
            cx.notify();
            return;
        };
        let field = if target.session_id == "active" {
            entry.field_path()
        } else {
            entry
                .sessions_dir()
                .join(&target.session_id)
                .join("field.jsonl")
        };
        if target.session_id == "active" {
            entry.active_label = name.clone();
        } else if let Some(session) = entry
            .sessions
            .iter_mut()
            .find(|session| session.id == target.session_id)
        {
            session.label = name.clone();
        }
        entry.bump_sessions_list_gen();
        let expected_gen = entry.sessions_list_gen;
        let root = entry.root.clone();
        let sessions_dir = entry.sessions_dir();
        let archived_ids_path = entry.archived_ids_path();
        let field_path = entry.field_path();
        // 若这个会话正开着，左栏显示名也跟着改。
        for session in self.open_sessions.iter_mut() {
            if session.workspace == target.workspace && session.session_id == target.session_id {
                session.label = name.clone();
            }
        }
        self.rename = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let snapshot = cx
                .background_executor()
                .spawn(async move {
                    if let Err(err) = wb_hadron::session::rename_session(&field, &name) {
                        log::warn!("重命名会话失败: {err}");
                    }
                    super::super::workspace::load_workspace_session_snapshot(
                        &sessions_dir,
                        &archived_ids_path,
                        &field_path,
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                this.apply_workspace_session_snapshot(root, expected_gen, snapshot, cx);
            })
            .ok();
        })
        .detach();
    }
}
