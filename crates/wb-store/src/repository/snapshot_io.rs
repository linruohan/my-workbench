//! 快照导出与导入。

use super::*;

impl MemoryWorkbenchRepository {
    /// 保存路径用：导出完整快照（含正文与本次变动的会话 id），并清掉内存里的
    /// 脏标记。写盘失败时调用方会 `mark_dirty`，下一次按全量重写。
    pub fn export_snapshot_for_save(&mut self) -> WorkbenchSnapshot {
        let snap = self.export_snapshot();
        self.dirty_message_threads.clear();
        self.rewrite_all_messages = false;
        snap
    }

    /// 直接保存快照（非导出路径）成功后清掉内存里的正文脏标记。
    pub fn clear_message_dirty(&mut self) {
        self.dirty_message_threads.clear();
        self.rewrite_all_messages = false;
    }

    pub fn export_snapshot(&self) -> WorkbenchSnapshot {
        self.export_snapshot_with(true)
    }

    /// Export without transcripts. The save path uses this when
    /// `agent_messages.json` on disk is already current: cloning every message
    /// body for a task-only edit is pure waste.
    pub fn export_snapshot_index_only(&self) -> WorkbenchSnapshot {
        self.export_snapshot_with(false)
    }

    fn export_snapshot_with(&self, include_messages: bool) -> WorkbenchSnapshot {
        let mut dirty_message_threads: Vec<String> = if include_messages {
            self.dirty_message_threads.iter().cloned().collect()
        } else {
            Vec::new()
        };
        dirty_message_threads.sort();
        WorkbenchSnapshot {
            tasks: self.list_tasks(),
            projects: self.list_projects(),
            buckets: self.buckets.clone(),
            today_order: self.today_order.clone(),
            board_order: self.board_order.clone(),
            tags: self.list_tags(),
            task_tags: self
                .task_tags
                .iter()
                .map(|(k, v)| {
                    let mut ids: Vec<_> = v.iter().cloned().collect();
                    ids.sort();
                    (k.clone(), ids)
                })
                .collect(),
            notes: self.list_notes(),
            notifications: self.notifications.clone(),
            timed_tasks: self.list_timed_tasks(),
            timed_runs: self.flatten_timed_runs(),
            agent_workspaces: self.list_agent_workspaces(),
            agent_threads: self.list_agent_threads(),
            agent_messages: if include_messages {
                self.list_agent_messages()
            } else {
                Vec::new()
            },
            dirty_message_threads,
            rewrite_all_messages: include_messages && self.rewrite_all_messages,
            agent_approvals: self.list_agent_approvals(),
            agent_events: self.flatten_agent_events(),
            tombstones: self.tombstones.clone(),
        }
    }

    pub fn import_snapshot(&mut self, snap: WorkbenchSnapshot) {
        self.tasks = snap
            .tasks
            .into_iter()
            .map(|mut task| {
                normalize_task_schedule(&mut task);
                (task.id.clone(), task)
            })
            .collect();
        self.projects = snap
            .projects
            .into_iter()
            .map(|p| (p.id.clone(), p))
            .collect();
        if !self.projects.contains_key(INBOX_PROJECT_ID) {
            self.projects
                .insert(INBOX_PROJECT_ID.into(), create_inbox_project(now_ms()));
        }
        self.buckets = snap.buckets;
        self.today_order = snap.today_order;
        self.board_order = snap.board_order;
        self.tags = snap.tags.into_iter().map(|t| (t.id.clone(), t)).collect();
        self.task_tags = snap
            .task_tags
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect();
        self.notes = snap.notes.into_iter().map(|n| (n.id.clone(), n)).collect();
        self.notifications = snap.notifications;
        self.timed_tasks = snap
            .timed_tasks
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        self.timed_runs = snapshot::snapshot_timed_runs(snap.timed_runs);
        self.agent_workspaces = snap
            .agent_workspaces
            .into_iter()
            .map(|w| (w.id.clone(), w))
            .collect();
        if self.agent_workspaces.is_empty() {
            let now = now_ms();
            let id = create_id(now);
            self.agent_workspaces.insert(
                id.clone(),
                AgentWorkspace {
                    id,
                    title: DEFAULT_AGENT_WORKSPACE_TITLE.into(),
                    root_path: None,
                    created_at: now,
                    updated_at: now,
                },
            );
        }
        self.agent_threads = snap
            .agent_threads
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        self.agent_messages = snap
            .agent_messages
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        self.rebuild_message_index();
        self.agent_approvals = snap
            .agent_approvals
            .into_iter()
            .map(|a| (a.id.clone(), a))
            .collect();
        self.agent_events = snapshot::snapshot_agent_events(snap.agent_events);
        self.tombstones = snap.tombstones;
        snapshot::prune_tombstones(&mut self.tombstones, now_ms());
        // 刚载入的内容与磁盘一致，除非之后真的改了消息，否则不必重写侧文件。
        self.agent_messages_serial = crate::persist::messages_serial_on_disk();
        self.dirty_message_threads.clear();
        self.rewrite_all_messages = false;
        // serial 由磁盘值重设，可能与索引里记的旧值碰撞，显式失效避免读到旧正文。
        *self.body_index.borrow_mut() = AgentBodyIndex::default();
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
    }
}
