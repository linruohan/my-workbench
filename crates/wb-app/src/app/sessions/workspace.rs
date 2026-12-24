//! 新会话、工作区切换与会话列表刷新。

use super::super::workspace::{PickedWorkspace, resolve_picked_workspace};
use super::*;

impl WorkbenchApp {
    /// 在当前工作区新开一个并行会话：建独立目录 + 独立 field，然后入池并前置。
    pub(super) fn new_session_in_active_workspace(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.workspaces.get(self.active_workspace) else {
            return;
        };
        let workspace = self.active_workspace;
        let sessions_dir = entry.sessions_dir();
        // 用时间戳做目录名；同一秒内重复点击时补序号，保证唯一。
        // 界面先按内存占住 id，磁盘探测和建目录放到后台。
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let id = next_parallel_session_id(&stamp, &|candidate| {
            self.session_id_reserved(workspace, candidate)
        });
        self.reserved_session_ids.push((workspace, id.clone()));
        let reserved: Vec<String> = self
            .reserved_session_ids
            .iter()
            .filter(|(index, _)| *index == workspace)
            .map(|(_, reserved)| reserved.clone())
            .collect();
        cx.spawn(async move |this, cx| {
            let stamp_for_disk = stamp.clone();
            let reserved_id = id.clone();
            let actual = cx
                .background_executor()
                .spawn(async move {
                    let actual = next_parallel_session_id(&stamp_for_disk, &|candidate| {
                        reserved
                            .iter()
                            .any(|taken| taken == candidate && taken != &reserved_id)
                            || sessions_dir.join(candidate).exists()
                    });
                    let _ = std::fs::create_dir_all(sessions_dir.join(&actual));
                    actual
                })
                .await;
            this.update(cx, |this, cx| {
                if actual != id {
                    if let Some(slot) = this
                        .reserved_session_ids
                        .iter_mut()
                        .find(|(index, reserved)| *index == workspace && reserved == &id)
                    {
                        slot.1 = actual.clone();
                    }
                }
                this.open_session_in_background(workspace, &actual, true, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn session_id_reserved(&self, workspace: usize, id: &str) -> bool {
        if self
            .reserved_session_ids
            .iter()
            .any(|(index, reserved)| *index == workspace && reserved == id)
        {
            return true;
        }
        if self
            .open_sessions
            .iter()
            .any(|session| session.workspace == workspace && session.session_id == id)
        {
            return true;
        }
        self.workspaces.get(workspace).is_some_and(|entry| {
            entry.sessions.iter().any(|session| session.id == id)
                || entry
                    .archived_ids
                    .as_ref()
                    .is_some_and(|ids| ids.iter().any(|archived| archived == id))
        })
    }

    pub(in crate::app) fn queue_save_workspace_state(
        &mut self,
        active: usize,
        cx: &mut Context<Self>,
    ) {
        let Ok(path) = wb_store::data_file_path(WORKSPACES_FILE) else {
            return;
        };
        let generation = self
            .workspace_save_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let watch = self.workspace_save_gen.clone();
        let roots = workspace_roots(&self.workspaces);
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .spawn(async move {
                    save_workspace_state_if_current(&path, &roots, active, &watch, generation);
                })
                .await;
        })
        .detach();
    }

    /// 15 秒 tick 与启动补齐用：在后台扫各工作区会话目录，避免列目录和读 field
    /// 卡住界面。左栏只画活动工作区，命令面板要列出全部工作区的会话。
    pub(in crate::app) fn refresh_workspace_sessions_in_background(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.refresh_workspace_sessions_in_background_with(false, cx);
    }

    /// `ensure_active_name` 为真时，先给当前活动工作区补默认会话名再读列表。
    pub(in crate::app) fn refresh_workspace_sessions_in_background_with(
        &mut self,
        ensure_active_name: bool,
        cx: &mut Context<Self>,
    ) {
        let active_root = self
            .workspaces
            .get(self.active_workspace)
            .map(|entry| entry.root.clone());
        let jobs: Vec<_> = self
            .workspaces
            .iter()
            .filter(|entry| !entry.offline)
            .map(|entry| {
                let ensure = ensure_active_name
                    && active_root.as_ref().is_some_and(|root| root == &entry.root);
                (
                    entry.root.clone(),
                    entry.sessions_list_gen,
                    entry.sessions_dir(),
                    entry.archived_ids_path(),
                    entry.field_path(),
                    ensure,
                )
            })
            .collect();
        for (root, expected_gen, sessions_dir, archived_ids_path, field_path, ensure) in jobs {
            cx.spawn(async move |this, cx| {
                let snapshot = cx
                    .background_executor()
                    .spawn(async move {
                        if ensure {
                            let _ = wb_hadron::session::ensure_session_name(&field_path);
                        }
                        super::super::workspace::load_workspace_session_snapshot(
                            &sessions_dir,
                            &archived_ids_path,
                            &field_path,
                        )
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let Some(index) = this.workspaces.iter().position(|entry| entry.root == root)
                    else {
                        return;
                    };
                    if !this.workspaces[index]
                        .apply_session_snapshot_if_current(expected_gen, snapshot)
                    {
                        return;
                    }
                    if index == this.active_workspace {
                        cx.notify();
                    }
                    let sessions = this.palette_sessions();
                    this.palette.update(cx, |palette, cx| {
                        palette.replace_session_hits(sessions, cx);
                    });
                })
                .ok();
            })
            .detach();
        }
    }

    /// 把后台读到的会话投影写回指定工作区，并同步命令面板里的会话行。
    pub(in crate::app) fn apply_workspace_session_snapshot(
        &mut self,
        root: std::path::PathBuf,
        expected_gen: u64,
        snapshot: super::super::workspace::WorkspaceSessionSnapshot,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.workspaces.iter().position(|entry| entry.root == root) else {
            return;
        };
        if self.workspaces[index].offline
            || self.workspaces[index].sessions_list_gen != expected_gen
        {
            return;
        }
        let _ = self.workspaces[index].apply_session_snapshot_if_current(expected_gen, snapshot);
        if index == self.active_workspace {
            cx.notify();
        }
        let sessions = self.palette_sessions();
        self.palette.update(cx, |palette, cx| {
            palette.replace_session_hits(sessions, cx);
        });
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
                self.workspaces.push(WorkspaceEntry::listed(root));
                self.workspaces.len() - 1
            }
        };
        // 新增工作区必须立刻落盘：`activate_workspace` 只在「真的切换了下标」时写，
        // 而首次添加时前后下标都是 0，不写的话下次启动就丢了。
        self.queue_save_workspace_state(index, cx);
        self.pending_new_session_after_activate = false;
        self.activate_workspace(index, session_id, window, cx);
    }

    /// 切换活动工作区：先在后台探测可达性，再换 field 根目录并打开默认会话。
    ///
    /// 默认会话 Chamber 同时充当左栏/设置用的壳；`resume` 有值时再打开指定会话。
    /// 首次加入工作区时下标可能仍是 0，只要会话池还是空的也要绑定。
    pub(super) fn activate_workspace(
        &mut self,
        index: usize,
        resume: Option<String>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.workspaces.get(index) else {
            return;
        };
        let root = entry.root.clone();
        self.workspace_activate_gen = self.workspace_activate_gen.wrapping_add(1);
        let generation = self.workspace_activate_gen;
        cx.spawn(async move |this, cx| {
            let online = cx
                .background_executor()
                .spawn({
                    let root = root.clone();
                    async move { probe_root_online(&root) }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.workspace_activate_gen != generation {
                    return;
                }
                let Some(current) = this.workspaces.get(index) else {
                    return;
                };
                if current.root != root {
                    return;
                }
                this.workspaces[index].apply_online(online);
                if !online {
                    this.pending_new_session_after_activate = false;
                    this.state.push_notification(
                        wb_domain::NotificationKind::System,
                        "工作区不可用",
                        &format!(
                            "路径当前不可达：{}\n插上磁盘或恢复网络后再点一次。",
                            root.display()
                        ),
                        None,
                    );
                    cx.notify();
                    return;
                }
                this.finish_activate_workspace(index, resume, cx);
            })
            .ok();
        })
        .detach();
    }

    fn finish_activate_workspace(
        &mut self,
        index: usize,
        resume: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.workspaces.get(index).cloned() else {
            return;
        };
        let workspace_ready = self
            .open_sessions
            .iter()
            .any(|session| session.workspace == index);
        let need_bind = index != self.active_workspace || !workspace_ready;
        self.pending_workspace_resume = None;
        if need_bind {
            self.session_open_gen = self.session_open_gen.wrapping_add(1);
            self.pending_session = None;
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
                self.stop_gluon_fields_in_background(old_fields, cx);
            }
            // 会话列表一律后台刷新：已读过的先用缓存，从没读过时左栏先空一截。
            // 默认会话名也在这次后台扫描里补齐，避免切工作区时同步读写 field。
            self.refresh_workspace_sessions_in_background_with(true, cx);
            self.queue_save_workspace_state(index, cx);
            self.sync_hadron_workspace_root();
            // 默认会话的 field 投影放到后台；壳 chamber 等投影完成后再收。
            // 若还要恢复指定会话，等默认会话入池后再打开，避免两次投影抢代次。
            self.pending_workspace_resume = resume.clone();
            self.open_session_in_background(index, "active", resume.is_none(), cx);
        }

        if !need_bind {
            if let Some(session_id) = resume {
                self.open_session_in_background(index, &session_id, true, cx);
            } else {
                self.set_nav(AppNav::Session, cx);
            }
        } else if resume.is_none() {
            self.set_nav(AppNav::Session, cx);
        } else {
            cx.notify();
        }
        if self.pending_new_session_after_activate {
            self.pending_new_session_after_activate = false;
            self.new_session_in_active_workspace(cx);
        }
    }

    /// 启动后在后台探测非活动工作区是否可达，避免网络路径堵住首帧。
    pub(in crate::app) fn probe_inactive_workspaces_in_background(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let jobs: Vec<_> = self
            .workspaces
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != self.active_workspace)
            .map(|(index, entry)| (index, entry.root.clone()))
            .collect();
        for (index, root) in jobs {
            cx.spawn(async move |this, cx| {
                let probe_root = root.clone();
                let online = cx
                    .background_executor()
                    .spawn(async move { probe_root_online(&probe_root) })
                    .await;
                this.update(cx, |this, cx| {
                    let Some(entry) = this.workspaces.get_mut(index) else {
                        return;
                    };
                    if entry.root != root {
                        return;
                    }
                    if entry.apply_online(online) {
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }
}
