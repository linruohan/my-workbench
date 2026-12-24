//! 工作区切换、会话池与守护进程收尾。

use super::workspace::*;
use super::*;
use crate::state::AppNav;

impl WorkbenchApp {
    /// 若该会话正开着，先把它关掉（停守护进程、从会话池移除）。返回是否关过。
    pub(super) fn close_session_if_open(
        &mut self,
        workspace: usize,
        session_id: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(open_index) = self
            .open_sessions
            .iter()
            .position(|session| session.belongs_to(workspace) && session.session_id == session_id)
        {
            self.close_open_session(open_index, cx);
            true
        } else {
            false
        }
    }

    /// 把焦点交给前台会话的输入框（没有打开会话时用壳 chamber 兜底）。
    pub(super) fn focus_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chamber = self.session_chamber();
        chamber.update(cx, |chamber, cx| chamber.focus_chat_input(window, cx));
    }

    /// 返回当前前台会话的 chamber；没有打开会话时为 None。
    pub(super) fn active_session_chamber(&self) -> Option<Entity<wb_hadron::app::Chamber>> {
        self.active_session
            .and_then(|index| self.open_sessions.get(index))
            .map(|session| session.chamber.clone())
    }

    /// 左栏、导航和设置用的工作区壳。
    pub(super) fn host_chamber(&self) -> Entity<wb_hadron::app::Chamber> {
        self.chamber.clone()
    }

    /// 聊天、右栏和 Hadron 浮层用的前台会话；没有打开会话时回落到壳。
    pub(super) fn session_chamber(&self) -> Entity<wb_hadron::app::Chamber> {
        self.active_session_chamber()
            .unwrap_or_else(|| self.host_chamber())
    }

    /// 默认会话打开后，把它收成工作区壳。
    ///
    /// 并行会话只替换聊天、右栏和设置里的座位/执行页；侧栏继续停在默认会话这份投影上。
    pub(super) fn adopt_workspace_shell(&mut self) {
        if let Some(session) = self.open_sessions.iter().find(|session| {
            session.workspace == self.active_workspace && session.session_id == "active"
        }) {
            self.chamber = session.chamber.clone();
            self._gluon = None;
        }
    }

    /// 把当前可达的 Hadron 工作区与前台会话写进 `AppState`，供定时投递定位 field。
    pub(super) fn sync_hadron_workspace_root(&self) {
        let root = self
            .workspaces
            .get(self.active_workspace)
            .filter(|entry| !entry.offline)
            .map(|entry| entry.root.to_string_lossy().to_string());
        let session = self
            .active_session
            .and_then(|index| self.open_sessions.get(index))
            .filter(|session| session.workspace == self.active_workspace)
            .map(|session| session.session_id.clone())
            .or_else(|| root.as_ref().map(|_| "active".to_string()));
        let index = root.as_ref().map(|_| self.active_workspace);
        self.state.with_mut(|s| {
            s.hadron_workspace_root = root;
            s.hadron_workspace_index = index;
            s.hadron_session_id = session;
        });
    }

    /// 定时投递之后把目标会话切到前台，让回复出现在用户正在看的聊天里。
    pub(super) fn focus_pending_hadron_session(&mut self, cx: &mut Context<Self>) {
        let Some((workspace, session_id)) = self.state.with(|s| s.pending_hadron_focus.clone())
        else {
            return;
        };
        let handle = cx
            .active_window()
            .or_else(|| cx.windows().into_iter().next());
        let Some(handle) = handle else {
            return;
        };
        self.state.with_mut(|s| s.pending_hadron_focus = None);
        let entity = cx.entity();
        let session_for_open = session_id.clone();
        if handle
            .update(cx, move |_, window, cx| {
                entity.update(cx, |this, cx| {
                    this.open_palette_session(workspace, &session_for_open, window, cx);
                })
            })
            .is_err()
        {
            self.state
                .with_mut(|s| s.pending_hadron_focus = Some((workspace, session_id)));
        }
    }

    /// 命令面板用的 Hadron 会话：(工作区下标, 会话 id, 显示名)。
    pub(crate) fn palette_sessions(&self) -> Vec<(usize, String, String)> {
        let mut out = Vec::new();
        for (index, entry) in self.workspaces.iter().enumerate() {
            if entry.offline {
                continue;
            }
            out.push((
                index,
                "active".into(),
                format!("{} · {}", entry.label, entry.active_label),
            ));
            for session in &entry.sessions {
                out.push((
                    index,
                    session.id.clone(),
                    format!("{} · {}", entry.label, session.label),
                ));
            }
        }
        out
    }

    /// 从命令面板打开一个 Hadron 会话。
    pub(crate) fn open_palette_session(
        &mut self,
        workspace: usize,
        session_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if workspace >= self.workspaces.len() || self.workspaces[workspace].offline {
            return;
        }
        if workspace != self.active_workspace {
            self.pending_new_session_after_activate = false;
            self.activate_workspace(workspace, Some(session_id.to_string()), window, cx);
            return;
        }
        self.open_session_in_background(workspace, session_id, true, cx);
    }

    /// 打开一个会话（已打开则直接前置）。
    ///
    /// `focus` 为真时切到会话页并持久化导航；启动恢复阶段传 false，
    /// 避免覆盖用户上次停留的页面。
    pub(super) fn open_session(
        &mut self,
        workspace: usize,
        session_id: &str,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.workspaces.get(workspace) else {
            return;
        };
        let root = entry.root.clone();
        let field = session_field_path(entry, session_id);
        if self.activate_open_session(workspace, session_id, focus, cx) {
            return;
        }
        // 会话池有上限：每个打开的会话都占一份 chamber 投影、lattice 事件缓存
        // 和一个 wb-gluon 守护进程。满了先关掉最久未用的非前台会话（只关界面，
        // 磁盘上的 field 保留，下次点开还能恢复）。
        // 先保证会话有名字（8 位随机串），左栏立即能显示有意义的内容。
        let label = wb_hadron::session::ensure_session_name(&field)
            .unwrap_or_else(|| session_id.to_string());
        wb_hadron::app::set_embedded_workspace(&root);
        let chamber_init = wb_hadron::app::prepare_embedded_at(&root, &field);
        self.finish_open_session(
            PendingSessionReady {
                generation: self.session_open_gen,
                workspace,
                session_id: session_id.to_string(),
                focus,
                label,
                field,
                init: chamber_init,
            },
            window,
            cx,
        );
    }

    /// 打开尚未入池的会话：field 投影放到后台，当前聊天先保持不动。
    pub(super) fn open_session_in_background(
        &mut self,
        workspace: usize,
        session_id: &str,
        focus: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.workspaces.get(workspace) else {
            return;
        };
        let root = entry.root.clone();
        let field = session_field_path(entry, session_id);
        if self.activate_open_session(workspace, session_id, focus, cx) {
            return;
        }
        self.session_open_gen = self.session_open_gen.wrapping_add(1);
        let generation = self.session_open_gen;
        let session_id = session_id.to_string();
        cx.spawn(async move |this, cx| {
            let field_for_load = field.clone();
            let session_for_load = session_id.clone();
            let prepared = cx
                .background_executor()
                .spawn(async move {
                    let label = wb_hadron::session::ensure_session_name(&field_for_load)
                        .unwrap_or(session_for_load);
                    let chamber_init = wb_hadron::app::prepare_embedded_at(&root, &field_for_load);
                    (label, chamber_init)
                })
                .await;
            this.update(cx, |this, cx| {
                if this.session_open_gen != generation {
                    return;
                }
                let (label, chamber_init) = prepared;
                this.pending_session = Some(PendingSessionReady {
                    generation,
                    workspace,
                    session_id,
                    focus,
                    label,
                    field,
                    init: chamber_init,
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 后台投影完成后，在有 Window 的这一帧创建 Chamber 并入池。
    pub(super) fn apply_pending_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_session.take() else {
            return;
        };
        if pending.generation != self.session_open_gen {
            return;
        }
        if pending.workspace != self.active_workspace {
            return;
        }
        if self.activate_open_session(pending.workspace, &pending.session_id, pending.focus, cx) {
            return;
        }
        let Some(root) = self
            .workspaces
            .get(pending.workspace)
            .map(|entry| entry.root.clone())
        else {
            return;
        };
        wb_hadron::app::set_embedded_workspace(&root);
        self.finish_open_session(pending, window, cx);
    }

    fn activate_open_session(
        &mut self,
        workspace: usize,
        session_id: &str,
        focus: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self
            .open_sessions
            .iter()
            .position(|session| session.belongs_to(workspace) && session.session_id == session_id)
        else {
            return false;
        };
        self.session_open_gen = self.session_open_gen.wrapping_add(1);
        self.pending_session = None;
        self.active_session = Some(index);
        self.touch_open_session(index);
        if session_id == "active" {
            self.adopt_workspace_shell();
        }
        if focus {
            self.set_nav(AppNav::Session, cx);
        } else {
            cx.notify();
        }
        self.sync_hadron_workspace_root();
        true
    }

    fn finish_open_session(
        &mut self,
        ready: PendingSessionReady,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.evict_lru_session(cx);
        let chamber = cx.new(|cx| wb_hadron::app::Chamber::embedded(ready.init, window, cx));
        configure_chamber(&chamber, &self.settings, window, cx);
        // 每个会话有独立运行目录，守护进程也按 field 单独拉起，互不干扰。
        // 探测/拉起放到后台线程：Windows 上创建 wb-gluon 进程有开销，放在点击回调里
        // 会卡住切换。订阅线程带退避重连（见 `rpc_client::run_subscriber`），守护
        // 进程稍后就绪即可收到 push；退出时按 field 统一收尾，不依赖这里的句柄。
        {
            let field_for_daemon = ready.field.clone();
            cx.background_executor()
                .spawn(async move {
                    let _ = wb_hadron::app::ensure_daemon_for_field(&field_for_daemon);
                })
                .detach();
        }
        let last_used = self.next_session_use();
        let is_default_session = ready.session_id == "active";
        self.open_sessions.push(OpenSession {
            workspace: ready.workspace,
            session_id: ready.session_id,
            label: ready.label,
            field_path: ready.field,
            chamber,
            last_used,
            _gluon: None,
        });
        self.active_session = Some(self.open_sessions.len() - 1);
        self.refresh_workspace_sessions_in_background(cx);
        if is_default_session {
            self.adopt_workspace_shell();
            if let Some(session_id) = self.pending_workspace_resume.take() {
                self.sync_hadron_workspace_root();
                cx.notify();
                self.open_session_in_background(ready.workspace, &session_id, true, cx);
                return;
            }
        }
        if ready.focus {
            self.set_nav(AppNav::Session, cx);
        } else {
            cx.notify();
        }
        self.sync_hadron_workspace_root();
    }

    pub(super) fn next_session_use(&mut self) -> u64 {
        self.session_use_seq = self.session_use_seq.wrapping_add(1);
        self.session_use_seq
    }

    pub(super) fn touch_open_session(&mut self, index: usize) {
        let seq = self.next_session_use();
        if let Some(session) = self.open_sessions.get_mut(index) {
            session.last_used = seq;
        }
    }

    /// 打开新会话前腾一个位置：关掉最久未用的非前台会话。
    pub(super) fn evict_lru_session(&mut self, cx: &mut Context<Self>) {
        if self.open_sessions.len() < MAX_OPEN_SESSIONS {
            return;
        }
        let Some(victim) = self
            .open_sessions
            .iter()
            .enumerate()
            .filter(|(index, session)| {
                Some(*index) != self.active_session && session.session_id != "active"
            })
            .min_by_key(|(_, session)| session.last_used)
            .map(|(index, _)| index)
        else {
            return;
        };
        log::info!(
            "会话池已满（{MAX_OPEN_SESSIONS}），关闭最久未用的会话: {}",
            self.open_sessions[victim].session_id
        );
        self.close_open_session(victim, cx);
    }

    /// 关闭一个已打开的会话（只关界面，不动磁盘上的 field，下次还能再打开）。
    pub(crate) fn close_open_session(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.open_sessions.len() {
            return;
        }
        // 默认会话同时是左栏/设置用的工作区壳，关掉会停掉壳还在用的守护进程。
        if self.open_sessions[index].session_id == "active" {
            return;
        }
        let session = self.open_sessions.remove(index);
        let field = session.field_path.clone();
        // 先释放 chamber，再在后台停守护进程，避免 RPC 还在等待时被强杀，
        // 也避免杀进程堵在点击回调里。
        drop(session);
        self.stop_gluon_fields_in_background(vec![field], cx);
        self.active_session = match self.active_session {
            // 关掉的是前台：优先落到原位置的后一个，没有就退到最后一个。
            Some(active) if active == index => {
                if self.open_sessions.is_empty() {
                    None
                } else {
                    Some(active.min(self.open_sessions.len() - 1))
                }
            }
            Some(active) if active > index => Some(active - 1),
            other => other,
        };
        self.sync_hadron_workspace_root();
        cx.notify();
    }
}

mod gluon;
mod nav;
mod rename;
mod workspace;
