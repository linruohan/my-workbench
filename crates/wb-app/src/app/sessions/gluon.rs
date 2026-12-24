//! 收集 field 路径并停止 gluon 守护进程。

use super::*;

impl WorkbenchApp {
    /// 收集本应用当前涉及的 field：每个工作区的默认 field + 已打开会话的 field。
    ///
    /// 退出时按这些 field 停守护进程；去重避免同一个默认 field 被停两次。
    pub(super) fn gluon_field_paths(&self) -> Vec<std::path::PathBuf> {
        let mut fields: Vec<std::path::PathBuf> = Vec::new();
        for entry in &self.workspaces {
            let field = entry.field_path();
            if !fields.contains(&field) {
                fields.push(field);
            }
        }
        for session in &self.open_sessions {
            if !fields.contains(&session.field_path) {
                fields.push(session.field_path.clone());
            }
        }
        fields
    }

    /// 停止本应用使用的所有 gluon 守护进程，避免退出后进程残留。
    ///
    /// 用 field 而不是子进程句柄来判断：应用可能复用了一个已在运行的守护进程
    /// （此时本进程没有 Child 句柄），但退出时同样应该把它收掉。
    pub(in crate::app) fn stop_gluon_daemons(&mut self) {
        for field in self.gluon_field_paths() {
            match wb_hadron::sys::stop_gluon_daemon(&field) {
                Ok(true) => log::info!("已停止守护进程: {}", field.display()),
                Ok(false) => {}
                Err(err) => log::warn!("停止守护进程失败 {}: {err}", field.display()),
            }
        }
        // 句柄清空，Drop 兜底时不会重复停止。
        self.open_sessions
            .iter_mut()
            .for_each(|session| session._gluon = None);
        self._gluon = None;
    }

    /// 在后台停掉指定 field 的守护进程。停完后若该会话又被打开，再拉起一次，
    /// 避免切走再切回时旧的停止任务把新进程杀掉。
    pub(in crate::app) fn stop_gluon_fields_in_background(
        &mut self,
        fields: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if fields.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let stopped = cx
                .background_executor()
                .spawn(async move {
                    for field in &fields {
                        match wb_hadron::sys::stop_gluon_daemon(field) {
                            Ok(true) => {
                                log::info!("已停止会话守护进程: {}", field.display())
                            }
                            Ok(false) => {}
                            Err(err) => {
                                log::warn!("停止会话守护进程失败 {}: {err}", field.display())
                            }
                        }
                    }
                    fields
                })
                .await;
            this.update(cx, |this, cx| {
                for session in &this.open_sessions {
                    if stopped.iter().any(|field| field == &session.field_path) {
                        let field = session.field_path.clone();
                        cx.background_executor()
                            .spawn(async move {
                                let _ = wb_hadron::app::ensure_daemon_for_field(&field);
                            })
                            .detach();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}
