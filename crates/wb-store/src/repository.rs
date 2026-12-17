use crate::snapshot::WorkbenchSnapshot;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use wb_domain::{
    AgentApproval, AgentEvent, AgentMessage, AgentThread, AgentWorkspace, AppNotification,
    DEFAULT_AGENT_WORKSPACE_TITLE, INBOX_PROJECT_ID, Note, NotificationKind, NotificationStatus,
    Project, ProjectBucket, Tag, Task, TimedRunRecord, TimedTask, Tombstone, TombstoneKind,
    create_id, create_inbox_project, create_task_draft, mark_task_complete, mark_task_incomplete,
    now_ms, try_advance_repeat,
};

/// 会话正文搜索索引：把每条非空消息的小写正文预先算好，按 `agent_messages_serial`
/// 失效。搜索命令面板每次按键都要遍历全部历史消息，原先每条消息现算一次
/// `to_lowercase()`（一次堆分配），400 会话 / 3200 条时约 2.8ms；索引只在消息
/// 变动后重建，查询只剩 `contains`，供 matching 与 excerpt 共用。
#[derive(Debug, Clone, Default)]
struct AgentBodyIndex {
    /// `None` 表示尚未构建；用哨兵而非 0，避免磁盘 serial 也是 0 时
    /// import 清空后误判为命中、读到空索引。
    serial: Option<u64>,
    /// 顺序与 `messages_by_thread` 的插入顺序一致，保证 excerpt 取「第一条命中」不变。
    entries: Vec<AgentBodyEntry>,
    /// thread id → entries 下标（插入顺序），excerpt 用。
    by_thread: HashMap<String, Vec<usize>>,
}

#[derive(Debug, Clone)]
struct AgentBodyEntry {
    thread_id: String,
    lower: String,
    /// `content.replace('\n', " ")`，片段截取用它，保持原文大小写。
    body: String,
}

#[derive(Debug, Clone)]
pub struct MemoryWorkbenchRepository {
    tasks: HashMap<String, Task>,
    projects: HashMap<String, Project>,
    buckets: HashMap<String, ProjectBucket>,
    today_order: Vec<String>,
    /// 看板每列的拖拽顺序（列 id → 任务 id）。未拖过的列没有条目。
    board_order: HashMap<String, Vec<String>>,
    tags: HashMap<String, Tag>,
    task_tags: HashMap<String, HashSet<String>>,
    notes: HashMap<String, Note>,
    notifications: Vec<AppNotification>,
    timed_tasks: HashMap<String, TimedTask>,
    /// Run history bucketed by task: append/pop_front is O(1) per tick instead
    /// of a linear scan plus remove over every run ever recorded.
    timed_runs: HashMap<String, VecDeque<TimedRunRecord>>,
    agent_workspaces: HashMap<String, AgentWorkspace>,
    agent_threads: HashMap<String, AgentThread>,
    agent_messages: HashMap<String, AgentMessage>,
    /// Message ids grouped by thread, so a transcript does not scan every message.
    messages_by_thread: HashMap<String, Vec<String>>,
    agent_approvals: HashMap<String, AgentApproval>,
    /// Session ledger bucketed by thread, capped with `pop_front`.
    agent_events: HashMap<String, VecDeque<AgentEvent>>,
    /// 删过的实体，按 `kind + id` 去重。合并时用它把别的设备上的旧副本剔掉；
    /// 90 天后或超出上限自动清理（见 `record_tombstone`）。
    tombstones: Vec<Tombstone>,
    /// Bumps only when transcripts change, so a save can skip rewriting
    /// `agent_messages` for task/timer edits.
    agent_messages_serial: u64,
    /// 自上次成功写盘以来正文发生变化的会话 id。正文按会话分片存放，
    /// 保存时只重写（或删除）这些分片。
    dirty_message_threads: HashSet<String>,
    /// 下一次保存整份重写所有会话分片（旧单文件迁移 / 写盘失败重试）。
    rewrite_all_messages: bool,
    /// 惰性构建的正文搜索索引；只在 serial 变化时重建。
    body_index: RefCell<AgentBodyIndex>,
    dirty: bool,
    /// Bumps on every mutation so views can reuse a sorted task list.
    revision: u64,
}

impl Default for MemoryWorkbenchRepository {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryWorkbenchRepository {
    pub fn new() -> Self {
        let now = now_ms();
        let mut projects = HashMap::new();
        projects.insert(INBOX_PROJECT_ID.into(), create_inbox_project(now));
        let mut agent_workspaces = HashMap::new();
        let ws_id = create_id(now);
        agent_workspaces.insert(
            ws_id.clone(),
            AgentWorkspace {
                id: ws_id,
                title: DEFAULT_AGENT_WORKSPACE_TITLE.into(),
                root_path: None,
                created_at: now,
                updated_at: now,
            },
        );
        Self {
            tasks: HashMap::new(),
            projects,
            buckets: HashMap::new(),
            today_order: Vec::new(),
            board_order: HashMap::new(),
            tags: HashMap::new(),
            task_tags: HashMap::new(),
            notes: HashMap::new(),
            notifications: Vec::new(),
            timed_tasks: HashMap::new(),
            timed_runs: HashMap::new(),
            agent_workspaces,
            agent_threads: HashMap::new(),
            agent_messages: HashMap::new(),
            messages_by_thread: HashMap::new(),
            agent_approvals: HashMap::new(),
            agent_events: HashMap::new(),
            tombstones: Vec::new(),
            agent_messages_serial: 0,
            dirty_message_threads: HashSet::new(),
            rewrite_all_messages: false,
            body_index: RefCell::new(AgentBodyIndex::default()),
            dirty: false,
            revision: 0,
        }
    }

    fn touch(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    fn touch_agent_messages(&mut self) {
        self.agent_messages_serial = self.agent_messages_serial.wrapping_add(1);
        self.touch();
    }

    /// 记录某个会话的正文变了（分片写盘只重写这个线程的文件）。
    fn touch_agent_messages_for(&mut self, thread_id: &str) {
        self.dirty_message_threads.insert(thread_id.to_string());
        self.touch_agent_messages();
    }

    /// Version of the transcript contents; monotonic within a process.
    pub fn agent_messages_serial(&self) -> u64 {
        self.agent_messages_serial
    }

    /// Force the next save to rewrite every transcript shard (used after a
    /// migration merged legacy transcripts into the sidecar files).
    pub fn mark_agent_messages_dirty(&mut self) {
        self.rewrite_all_messages = true;
        self.touch_agent_messages();
    }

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

    pub fn data_revision(&self) -> u64 {
        self.revision
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    pub fn mark_dirty(&mut self) {
        self.touch();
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

    /// 记一条墓碑。同一实体重复删除只保留最晚的时间；过期条目顺手清掉，
    /// 免得列表随使用年限无限增长。
    pub fn record_tombstone(&mut self, kind: TombstoneKind, id: &str) {
        let now = now_ms();
        if let Some(existing) = self
            .tombstones
            .iter_mut()
            .find(|t| t.kind == kind && t.id == id)
        {
            existing.deleted_at = existing.deleted_at.max(now);
        } else {
            self.tombstones.push(Tombstone {
                kind,
                id: id.to_string(),
                deleted_at: now,
            });
        }
        prune_tombstones(&mut self.tombstones, now);
        self.touch();
    }

    pub fn tombstones(&self) -> &[Tombstone] {
        &self.tombstones
    }

    pub fn import_snapshot(&mut self, snap: WorkbenchSnapshot) {
        self.tasks = snap.tasks.into_iter().map(|t| (t.id.clone(), t)).collect();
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
        self.timed_runs = snapshot_timed_runs(snap.timed_runs);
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
        self.agent_events = snapshot_agent_events(snap.agent_events);
        self.tombstones = snap.tombstones;
        prune_tombstones(&mut self.tombstones, now_ms());
        // 刚载入的内容与磁盘一致，除非之后真的改了消息，否则不必重写侧文件。
        self.agent_messages_serial = crate::persist::messages_serial_on_disk();
        self.dirty_message_threads.clear();
        self.rewrite_all_messages = false;
        // serial 由磁盘值重设，可能与索引里记的旧值碰撞，显式失效避免读到旧正文。
        *self.body_index.borrow_mut() = AgentBodyIndex::default();
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn tasks(&self) -> impl Iterator<Item = &Task> {
        self.tasks.values()
    }

    pub fn list_tasks(&self) -> Vec<Task> {
        let mut v: Vec<_> = self.tasks.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    pub fn get_task(&self, id: &str) -> Option<&Task> {
        self.tasks.get(id)
    }

    pub fn upsert_task(&mut self, task: Task) {
        self.tasks.insert(task.id.clone(), task);
        self.touch();
    }

    pub fn create_task(&mut self, title: &str, project_id: Option<&str>) -> Task {
        let task = create_task_draft(title, project_id, None, None);
        self.upsert_task(task.clone());
        task
    }

    pub fn complete_task(&mut self, id: &str) -> Option<Task> {
        let now = now_ms();
        let task = self.tasks.get_mut(id)?;
        if try_advance_repeat(task, now) {
            let out = task.clone();
            self.touch();
            return Some(out);
        }
        mark_task_complete(task, now);
        let out = task.clone();
        self.touch();
        Some(out)
    }

    pub fn incomplete_task(&mut self, id: &str) -> Option<Task> {
        let now = now_ms();
        let task = self.tasks.get_mut(id)?;
        mark_task_incomplete(task, now);
        let out = task.clone();
        self.touch();
        Some(out)
    }

    /// 完成时间早于 `cutoff_ms` 且整棵子树都达到同一条件的任务（`done_on` 缺省用
    /// `updated_at`），按创建时间排序。供设置页「归档旧完成任务」使用：
    /// 只要有一个未达标的子任务就不收父任务，免得级联删除带走完好的子任务。
    pub fn archivable_done_tasks(&self, cutoff_ms: i64) -> Vec<Task> {
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for task in self.tasks.values() {
            if let Some(parent) = task.parent_id.as_deref() {
                children.entry(parent).or_default().push(task.id.as_str());
            }
        }
        let mut memo: HashMap<String, bool> = HashMap::new();
        let mut out: Vec<Task> = self
            .tasks
            .values()
            .filter(|task| {
                archivable(
                    &self.tasks,
                    &children,
                    task.id.as_str(),
                    cutoff_ms,
                    &mut memo,
                )
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    pub fn delete_task(&mut self, id: &str) {
        if self.tasks.remove(id).is_some() {
            self.record_tombstone(TombstoneKind::Task, id);
        } else {
            // 子任务在级联里也会走到这里；没删到就不必留墓碑。
            return;
        }
        self.task_tags.remove(id);
        self.today_order.retain(|x| x != id);
        for lane in self.board_order.values_mut() {
            lane.retain(|x| x != id);
        }
        // cascade children
        let children: Vec<_> = self
            .tasks
            .values()
            .filter(|t| t.parent_id.as_deref() == Some(id))
            .map(|t| t.id.clone())
            .collect();
        for cid in children {
            self.delete_task(&cid);
        }
        self.touch();
    }

    pub fn get_project(&self, id: &str) -> Option<&Project> {
        self.projects.get(id)
    }

    pub fn list_projects(&self) -> Vec<Project> {
        let mut v: Vec<_> = self.projects.values().cloned().collect();
        v.sort_by(|a, b| {
            if a.id == INBOX_PROJECT_ID {
                return std::cmp::Ordering::Less;
            }
            if b.id == INBOX_PROJECT_ID {
                return std::cmp::Ordering::Greater;
            }
            a.created_at.cmp(&b.created_at)
        });
        v
    }

    pub fn create_project(&mut self, title: &str) -> Project {
        let now = now_ms();
        let p = Project {
            id: create_id(now),
            title: title.trim().to_string(),
            is_archived: false,
            is_done: false,
            done_on: None,
            created_at: now,
            updated_at: now,
        };
        self.projects.insert(p.id.clone(), p.clone());
        self.buckets.insert(p.id.clone(), ProjectBucket::Active);
        self.touch();
        p
    }

    pub fn rename_project(&mut self, id: &str, title: &str) -> Option<Project> {
        {
            let p = self.projects.get_mut(id)?;
            p.title = title.trim().to_string();
            p.updated_at = now_ms();
        }
        self.touch();
        self.projects.get(id).cloned()
    }

    pub fn set_project_archived(&mut self, id: &str, archived: bool) -> Option<Project> {
        if id == INBOX_PROJECT_ID {
            return None;
        }
        {
            let p = self.projects.get_mut(id)?;
            p.is_archived = archived;
            p.updated_at = now_ms();
        }
        self.buckets.insert(
            id.to_string(),
            if archived {
                ProjectBucket::Backlog
            } else {
                ProjectBucket::Active
            },
        );
        self.touch();
        self.projects.get(id).cloned()
    }

    /// Removes a project and every task that belongs to it. The inbox cannot be deleted.
    pub fn delete_project(&mut self, id: &str) -> bool {
        if id == INBOX_PROJECT_ID || !self.projects.contains_key(id) {
            return false;
        }
        self.projects.remove(id);
        self.buckets.remove(id);
        self.record_tombstone(TombstoneKind::Project, id);
        let task_ids: Vec<String> = self
            .tasks
            .values()
            .filter(|task| task.project_id == id)
            .map(|task| task.id.clone())
            .collect();
        for task_id in task_ids {
            if self.tasks.contains_key(&task_id) {
                self.delete_task(&task_id);
            }
        }
        self.touch();
        true
    }

    pub fn today_order(&self) -> &[String] {
        &self.today_order
    }

    /// 拖拽后的今日顺序整体落盘（顺序就是传进来的 id 序列）。
    pub fn set_today_order(&mut self, ids: Vec<String>) {
        if self.today_order == ids {
            return;
        }
        self.today_order = ids;
        self.touch();
    }

    /// 某一列（`active` / `backlog` / `done`）的手动顺序，没拖过就是空。
    pub fn board_order(&self, lane: &str) -> &[String] {
        self.board_order.get(lane).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn set_board_order(&mut self, lane: &str, ids: Vec<String>) {
        if self.board_order(lane) == ids.as_slice() {
            return;
        }
        self.board_order.insert(lane.to_string(), ids);
        self.touch();
    }

    pub fn get_tag(&self, id: &str) -> Option<&Tag> {
        self.tags.get(id)
    }

    /// Count only: the tags page header needs a number, not a cloned list.
    pub fn tag_count(&self) -> usize {
        self.tags.len()
    }

    pub fn list_tags(&self) -> Vec<Tag> {
        let mut v: Vec<_> = self.tags.values().cloned().collect();
        v.sort_by_key(|a| a.title.clone());
        v
    }

    pub fn create_tag(&mut self, title: &str) -> Tag {
        let title = title.trim();
        if let Some(existing) = self.tags.values().find(|t| t.title == title) {
            return existing.clone();
        }
        let now = now_ms();
        let tag = Tag {
            id: create_id(now),
            title: title.to_string(),
            color: None,
        };
        self.tags.insert(tag.id.clone(), tag.clone());
        self.touch();
        tag
    }

    pub fn tags_for_task(&self, task_id: &str) -> Vec<Tag> {
        let Some(ids) = self.task_tags.get(task_id) else {
            return Vec::new();
        };
        let mut v: Vec<_> = ids
            .iter()
            .filter_map(|id| self.tags.get(id).cloned())
            .collect();
        v.sort_by_key(|a| a.title.clone());
        v
    }

    pub fn add_tag_to_task(&mut self, task_id: &str, tag_id: &str) {
        self.task_tags
            .entry(task_id.to_string())
            .or_default()
            .insert(tag_id.to_string());
        self.touch();
    }

    pub fn remove_tag_from_task(&mut self, task_id: &str, tag_id: &str) {
        if let Some(set) = self.task_tags.get_mut(task_id) {
            set.remove(tag_id);
            self.touch();
        }
    }

    /// Root-level incomplete tasks that carry `tag_id` (or all tagged roots if looking up counts).
    pub fn task_has_tag(&self, task_id: &str, tag_id: &str) -> bool {
        self.task_tags
            .get(task_id)
            .map(|set| set.contains(tag_id))
            .unwrap_or(false)
    }

    pub fn count_tasks_for_tag(&self, tag_id: &str) -> usize {
        self.task_tags
            .values()
            .filter(|set| set.contains(tag_id))
            .count()
    }

    pub fn rename_tag(&mut self, id: &str, title: &str) -> bool {
        let title = title.trim();
        if title.is_empty() || !self.tags.contains_key(id) {
            return false;
        }
        if self
            .tags
            .values()
            .any(|tag| tag.id != id && tag.title == title)
        {
            return false;
        }
        if let Some(tag) = self.tags.get_mut(id) {
            tag.title = title.to_string();
            self.touch();
            return true;
        }
        false
    }

    pub fn delete_tag(&mut self, id: &str) -> bool {
        if self.tags.remove(id).is_none() {
            return false;
        }
        for tags in self.task_tags.values_mut() {
            tags.remove(id);
        }
        self.record_tombstone(TombstoneKind::Tag, id);
        self.touch();
        true
    }

    pub fn list_notes(&self) -> Vec<Note> {
        let mut v: Vec<_> = self.notes.values().cloned().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        v
    }

    pub fn upsert_note(&mut self, note: Note) {
        self.notes.insert(note.id.clone(), note);
        self.touch();
    }

    pub fn get_note(&self, id: &str) -> Option<&Note> {
        self.notes.get(id)
    }

    pub fn delete_note(&mut self, id: &str) -> bool {
        let removed = self.notes.remove(id).is_some();
        if removed {
            self.record_tombstone(TombstoneKind::Note, id);
            self.touch();
        }
        removed
    }

    pub fn create_note(&mut self, title: &str, body_md: &str) -> Note {
        let now = now_ms();
        let note = Note {
            id: create_id(now),
            project_id: None,
            title: title.to_string(),
            body_md: body_md.to_string(),
            created_at: now,
            updated_at: now,
        };
        self.upsert_note(note.clone());
        note
    }

    pub fn list_notifications(&self) -> Vec<AppNotification> {
        self.notifications.clone()
    }

    /// Count that the title-bar bell needs. Cloning every notification (with
    /// body text) on each redraw was the whole cost of the header.
    pub fn unread_count(&self) -> usize {
        self.notifications
            .iter()
            .filter(|n| {
                matches!(
                    n.status,
                    NotificationStatus::Pending | NotificationStatus::Delivered
                )
            })
            .count()
    }

    /// Hard cap so a long-lived install does not grow into tens of thousands of
    /// notifications — every open of the panel then clones all of them.
    pub fn trim_notifications(&mut self) {
        const MAX: usize = 500;
        if self.notifications.len() <= MAX {
            return;
        }
        let mut excess = self.notifications.len() - MAX;
        // 先收掉已关闭的（旧 → 新），从末尾往前扫。
        let mut i = self.notifications.len();
        while excess > 0 && i > 0 {
            i -= 1;
            if self.notifications[i].status == NotificationStatus::Dismissed {
                self.notifications.remove(i);
                excess -= 1;
            }
        }
        while excess > 0 && !self.notifications.is_empty() {
            self.notifications.pop();
            excess -= 1;
        }
        self.touch();
    }

    /// Drop notifications that no longer earn their place: closed ones older
    /// than a week, and anything delivered more than a month ago.
    ///
    /// The count cap alone only bounds how many rows exist; a long-lived
    /// install still carried every dismissed notice forever, and each panel
    /// open cloned them. Returns how many rows were dropped so the caller can
    /// decide whether a redraw is needed.
    pub fn prune_notifications(&mut self, now: i64) -> usize {
        const DISMISSED_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
        const ANY_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
        let before = self.notifications.len();
        self.notifications.retain(|n| {
            // 旧数据没有 updated_at 时退回 created_at，避免被当成「很久以前」。
            let stamp = n.updated_at.max(n.created_at);
            let age = now.saturating_sub(stamp);
            match n.status {
                NotificationStatus::Dismissed | NotificationStatus::Acted => age < DISMISSED_TTL_MS,
                _ => age < ANY_TTL_MS,
            }
        });
        let removed = before - self.notifications.len();
        if removed > 0 {
            self.touch();
        }
        removed
    }

    pub fn push_notification(
        &mut self,
        kind: NotificationKind,
        title: &str,
        body: &str,
        ref_id: Option<&str>,
    ) -> AppNotification {
        let now = now_ms();
        let n = AppNotification {
            id: create_id(now),
            kind,
            title: title.into(),
            body: body.into(),
            // 目前只有任务提醒会带关联 id；把它标成 `task`，面板就能只对
            // 真正可打开的通知显示「打开」，Agent/系统通知不会误跳任务。
            ref_type: ref_id.map(|_| "task".to_string()),
            ref_id: ref_id.map(|s| s.to_string()),
            fire_at: now,
            status: NotificationStatus::Delivered,
            snooze_until: None,
            created_at: now,
            updated_at: now,
        };
        self.notifications.insert(0, n.clone());
        self.trim_notifications();
        self.touch();
        n
    }

    pub fn dismiss_notification(&mut self, id: &str) {
        if let Some(n) = self.notifications.iter_mut().find(|n| n.id == id) {
            n.status = NotificationStatus::Dismissed;
            n.snooze_until = None;
            n.updated_at = now_ms();
            self.touch();
        }
    }

    pub fn snooze_notification(&mut self, id: &str, until_ms: i64) {
        if let Some(n) = self.notifications.iter_mut().find(|n| n.id == id) {
            n.status = NotificationStatus::Snoozed;
            n.snooze_until = Some(until_ms);
            n.fire_at = until_ms;
            n.updated_at = now_ms();
            self.touch();
        }
    }

    /// Bring snoozed notifications back when their snooze window ends.
    pub fn wake_snoozed_notifications(&mut self, now: i64) -> usize {
        let mut woken = 0usize;
        for n in &mut self.notifications {
            if n.status == NotificationStatus::Snoozed
                && n.snooze_until.map(|t| t <= now).unwrap_or(true)
            {
                n.status = NotificationStatus::Delivered;
                n.snooze_until = None;
                n.updated_at = now;
                woken += 1;
            }
        }
        if woken > 0 {
            self.touch();
        }
        woken
    }

    pub fn dismiss_all_notifications(&mut self) {
        let now = now_ms();
        let mut changed = false;
        for n in &mut self.notifications {
            if !matches!(n.status, NotificationStatus::Dismissed) {
                n.status = NotificationStatus::Dismissed;
                n.updated_at = now;
                changed = true;
            }
        }
        if changed {
            self.touch();
        }
    }

    pub fn list_timed_tasks(&self) -> Vec<TimedTask> {
        let mut v: Vec<_> = self.timed_tasks.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    pub fn upsert_timed_task(&mut self, task: TimedTask) {
        self.timed_tasks.insert(task.id.clone(), task);
        self.touch();
    }

    pub fn delete_timed_task(&mut self, id: &str) {
        if self.timed_tasks.remove(id).is_some() {
            self.record_tombstone(TombstoneKind::TimedTask, id);
        }
        self.timed_runs.remove(id);
        self.touch();
    }

    pub fn get_timed_task(&self, id: &str) -> Option<&TimedTask> {
        self.timed_tasks.get(id)
    }

    pub fn append_timed_run(&mut self, record: TimedRunRecord) {
        const CAP: usize = 200;
        let task_id = record.task_id.clone();
        let runs = self.timed_runs.entry(task_id).or_default();
        runs.push_back(record);
        while runs.len() > CAP {
            runs.pop_front();
        }
        self.touch();
    }

    pub fn list_timed_runs(&self, task_id: &str) -> Vec<TimedRunRecord> {
        let mut runs: Vec<_> = self
            .timed_runs
            .get(task_id)
            .map(|runs| runs.iter().cloned().collect())
            .unwrap_or_default();
        runs.sort_by_key(|run| std::cmp::Reverse(run.ran_at));
        runs
    }

    /// Stable order for snapshots so an untouched file does not churn.
    fn flatten_timed_runs(&self) -> Vec<TimedRunRecord> {
        let mut runs: Vec<_> = self.timed_runs.values().flatten().cloned().collect();
        runs.sort_by(|a, b| (a.ran_at, &a.id).cmp(&(b.ran_at, &b.id)));
        runs
    }

    pub fn list_agent_workspaces(&self) -> Vec<AgentWorkspace> {
        let mut v: Vec<_> = self.agent_workspaces.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    pub fn list_agent_threads(&self) -> Vec<AgentThread> {
        let mut v: Vec<_> = self.agent_threads.values().cloned().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        v
    }

    pub fn get_agent_thread(&self, id: &str) -> Option<&AgentThread> {
        self.agent_threads.get(id)
    }

    pub fn set_session_todos(&mut self, id: &str, todos: Vec<wb_domain::AgentSessionTodo>) -> bool {
        let Some(thread) = self.agent_threads.get_mut(id) else {
            return false;
        };
        if thread.session_todos == todos {
            return false;
        }
        thread.session_todos = todos;
        thread.updated_at = now_ms();
        self.touch();
        true
    }

    pub fn set_session_goal(
        &mut self,
        id: &str,
        goal: Option<wb_domain::AgentSessionGoal>,
    ) -> bool {
        let Some(thread) = self.agent_threads.get_mut(id) else {
            return false;
        };
        if thread.session_goal == goal {
            return false;
        }
        thread.session_goal = goal;
        thread.updated_at = now_ms();
        self.touch();
        true
    }

    pub fn set_thread_cwd(&mut self, id: &str, cwd: Option<String>) -> bool {
        let Some(thread) = self.agent_threads.get_mut(id) else {
            return false;
        };
        let cwd = cwd.and_then(|path| {
            let path = path.trim().to_string();
            if path.is_empty() { None } else { Some(path) }
        });
        if thread.cwd == cwd {
            return false;
        }
        thread.cwd = cwd;
        thread.updated_at = now_ms();
        self.touch();
        true
    }

    pub fn upsert_agent_thread(&mut self, thread: AgentThread) {
        self.agent_threads.insert(thread.id.clone(), thread);
        self.touch();
    }

    pub fn delete_agent_thread(&mut self, id: &str) {
        if self.agent_threads.remove(id).is_some() {
            self.record_tombstone(TombstoneKind::AgentThread, id);
        }
        self.agent_messages.retain(|_, m| m.thread_id != id);
        self.messages_by_thread.remove(id);
        self.agent_events.remove(id);
        self.touch_agent_messages_for(id);
    }

    pub fn upsert_agent_workspace(&mut self, ws: AgentWorkspace) {
        self.agent_workspaces.insert(ws.id.clone(), ws);
        self.touch();
    }

    pub fn list_agent_messages(&self) -> Vec<AgentMessage> {
        let mut v: Vec<_> = self.agent_messages.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    /// 取得当前正文索引；serial 变化时按 `messages_by_thread` 的插入顺序重建。
    /// 返回 `Ref` 让 matching 与 excerpt 共用同一次构建。
    fn body_index(&self) -> std::cell::Ref<'_, AgentBodyIndex> {
        // 先把 serial 读成标量：if 条件里的临时 `Ref` 会活到整个 if 结束，
        // 那样 block 里的 `borrow_mut()` 会因重复借用而 panic。
        let cached_serial = self.body_index.borrow().serial;
        if cached_serial != Some(self.agent_messages_serial) {
            let mut entries = Vec::new();
            let mut by_thread = HashMap::new();
            for (thread_id, ids) in &self.messages_by_thread {
                let mut slots = Vec::with_capacity(ids.len());
                for id in ids {
                    let Some(message) = self.agent_messages.get(id) else {
                        continue;
                    };
                    if message.content.is_empty() {
                        continue;
                    }
                    slots.push(entries.len());
                    entries.push(AgentBodyEntry {
                        thread_id: thread_id.clone(),
                        lower: message.content.to_lowercase(),
                        body: message.content.replace('\n', " "),
                    });
                }
                if !slots.is_empty() {
                    by_thread.insert(thread_id.clone(), slots);
                }
            }
            *self.body_index.borrow_mut() = AgentBodyIndex {
                serial: Some(self.agent_messages_serial),
                entries,
                by_thread,
            };
        }
        self.body_index.borrow()
    }

    /// Threads whose message bodies contain `query`.
    ///
    /// 走小写正文索引：查询只做 `contains`，不再为每条消息现算 `to_lowercase()`。
    /// Matching ignores case, so callers may pass the raw query.
    pub fn agent_thread_ids_matching(&self, query: &str) -> std::collections::HashSet<String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return std::collections::HashSet::new();
        }
        let index = self.body_index();
        index
            .entries
            .iter()
            .filter(|entry| entry.lower.contains(&needle))
            .map(|entry| entry.thread_id.clone())
            .collect()
    }

    /// A short excerpt around `query` in `thread_id`'s first matching message.
    pub fn agent_message_excerpt(&self, thread_id: &str, query: &str) -> Option<String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let index = self.body_index();
        let entry = index.by_thread.get(thread_id)?.iter().find_map(|&i| {
            let entry = &index.entries[i];
            entry.lower.contains(&needle).then_some(entry)
        })?;
        // `body` 只把 '\n' 换成空格（同为 1 char / 1 byte），字节偏移与 lower 一致。
        let at = entry.lower.find(&needle).unwrap_or(0);
        let start = at.saturating_sub(12);
        let text: String = entry.body.chars().skip(start).take(48).collect();
        Some(format!("…{text}"))
    }

    fn rebuild_message_index(&mut self) {
        self.messages_by_thread.clear();
        for message in self.agent_messages.values() {
            self.messages_by_thread
                .entry(message.thread_id.clone())
                .or_default()
                .push(message.id.clone());
        }
    }

    pub fn messages_for_thread(&self, thread_id: &str) -> Vec<AgentMessage> {
        let Some(ids) = self.messages_by_thread.get(thread_id) else {
            return Vec::new();
        };
        let mut v = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(message) = self.agent_messages.get(id) {
                v.push(message.clone());
            }
        }
        v.sort_by_key(|message| message.created_at);
        v
    }

    pub fn upsert_agent_message(&mut self, msg: AgentMessage) {
        let mut moved_from: Option<String> = None;
        if let Some(previous) = self.agent_messages.get(&msg.id)
            && previous.thread_id != msg.thread_id
        {
            let previous_thread = previous.thread_id.clone();
            if let Some(bucket) = self.messages_by_thread.get_mut(&previous_thread) {
                bucket.retain(|id| id != &msg.id);
            }
            moved_from = Some(previous_thread);
        }
        let thread_id = msg.thread_id.clone();
        let bucket = self
            .messages_by_thread
            .entry(thread_id.clone())
            .or_default();
        if !bucket.iter().any(|id| id == &msg.id) {
            bucket.push(msg.id.clone());
        }
        self.agent_messages.insert(msg.id.clone(), msg);
        self.touch_agent_messages_for(&thread_id);
        if let Some(previous_thread) = moved_from {
            self.touch_agent_messages_for(&previous_thread);
        }
    }

    pub fn clear_agent_messages(&mut self, thread_id: &str) {
        self.agent_messages.retain(|_, m| m.thread_id != thread_id);
        self.messages_by_thread.remove(thread_id);
        self.agent_approvals.retain(|_, a| a.thread_id != thread_id);
        self.agent_events.remove(thread_id);
        if let Some(thread) = self.agent_threads.get_mut(thread_id) {
            thread.queue_json = None;
            thread.updated_at = now_ms();
        }
        self.touch_agent_messages_for(thread_id);
    }

    /// Insert `summary` and drop the messages whose ids are listed in `replaced`.
    pub fn compact_agent_history(
        &mut self,
        thread_id: &str,
        summary: AgentMessage,
        replaced: &[String],
    ) {
        if replaced.is_empty() {
            return;
        }
        self.agent_messages
            .retain(|id, _| !replaced.iter().any(|r| r == id));
        self.agent_approvals
            .retain(|_, a| a.thread_id != thread_id || a.created_at >= summary.created_at);
        self.agent_messages
            .insert(summary.id.clone(), summary.clone());
        self.rebuild_message_index();
        if let Some(thread) = self.agent_threads.get_mut(thread_id) {
            thread.updated_at = now_ms();
        }
        self.touch_agent_messages_for(thread_id);
    }

    /// Drop messages in `thread_id` created at or after `created_at` (inclusive).
    pub fn truncate_agent_messages_at(&mut self, thread_id: &str, created_at: i64) {
        self.agent_messages
            .retain(|_, m| m.thread_id != thread_id || m.created_at < created_at);
        self.rebuild_message_index();
        self.agent_approvals
            .retain(|_, a| a.thread_id != thread_id || a.created_at < created_at);
        if let Some(events) = self.agent_events.get_mut(thread_id) {
            events.retain(|event| event.created_at < created_at);
        }
        if let Some(thread) = self.agent_threads.get_mut(thread_id) {
            thread.updated_at = now_ms();
        }
        self.touch_agent_messages_for(thread_id);
    }

    /// 清理早于 `before_ms` 的会话正文（保留最近的对话上下文）；
    /// 返回删掉的条数。线程本身、审批与事件账本不动。
    pub fn prune_agent_messages_before(&mut self, before_ms: i64) -> usize {
        let affected: HashSet<String> = self
            .agent_messages
            .values()
            .filter(|m| m.created_at < before_ms)
            .map(|m| m.thread_id.clone())
            .collect();
        if affected.is_empty() {
            return 0;
        }
        let before = self.agent_messages.len();
        self.agent_messages.retain(|_, m| m.created_at >= before_ms);
        self.rebuild_message_index();
        for thread_id in affected {
            self.dirty_message_threads.insert(thread_id);
        }
        self.touch_agent_messages();
        before - self.agent_messages.len()
    }

    const AGENT_EVENT_CAP: usize = 400;

    /// Append a session ledger line and keep the newest 400 events for that thread.
    pub fn append_agent_event(&mut self, event: AgentEvent) {
        let events = self
            .agent_events
            .entry(event.thread_id.clone())
            .or_default();
        events.push_back(event);
        while events.len() > Self::AGENT_EVENT_CAP {
            events.pop_front();
        }
        self.touch();
    }

    pub fn agent_events_for_thread(&self, thread_id: &str) -> Vec<AgentEvent> {
        self.agent_events
            .get(thread_id)
            .map(|events| events.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Stable order for snapshots so an untouched file does not churn.
    fn flatten_agent_events(&self) -> Vec<AgentEvent> {
        let mut events: Vec<_> = self.agent_events.values().flatten().cloned().collect();
        events.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        events
    }

    pub fn list_agent_approvals(&self) -> Vec<AgentApproval> {
        let mut v: Vec<_> = self.agent_approvals.values().cloned().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        v
    }

    pub fn upsert_agent_approval(&mut self, a: AgentApproval) {
        self.agent_approvals.insert(a.id.clone(), a);
        self.touch();
    }
}

/// Group a snapshot's flat run list into the per-task buckets used at runtime.
fn snapshot_timed_runs(runs: Vec<TimedRunRecord>) -> HashMap<String, VecDeque<TimedRunRecord>> {
    let mut map: HashMap<String, VecDeque<TimedRunRecord>> = HashMap::new();
    for run in runs {
        map.entry(run.task_id.clone()).or_default().push_back(run);
    }
    for bucket in map.values_mut() {
        while bucket.len() > 200 {
            bucket.pop_front();
        }
    }
    map
}

/// Group a snapshot's flat event list into the per-thread buckets used at runtime.
fn snapshot_agent_events(events: Vec<AgentEvent>) -> HashMap<String, VecDeque<AgentEvent>> {
    let mut map: HashMap<String, VecDeque<AgentEvent>> = HashMap::new();
    for event in events {
        map.entry(event.thread_id.clone())
            .or_default()
            .push_back(event);
    }
    for bucket in map.values_mut() {
        while bucket.len() > MemoryWorkbenchRepository::AGENT_EVENT_CAP {
            bucket.pop_front();
        }
    }
    map
}

/// 一个任务能否整棵归档：自身完成得够早，且所有子任务也都能归档。
fn archivable(
    tasks: &HashMap<String, Task>,
    children: &HashMap<&str, Vec<&str>>,
    id: &str,
    cutoff_ms: i64,
    memo: &mut HashMap<String, bool>,
) -> bool {
    if let Some(&known) = memo.get(id) {
        return known;
    }
    let ok = match tasks.get(id) {
        None => false,
        Some(task) => {
            let done_at = task.done_on.unwrap_or(task.updated_at);
            task.is_done
                && done_at < cutoff_ms
                && children.get(id).is_none_or(|kids| {
                    kids.iter()
                        .all(|kid| archivable(tasks, children, kid, cutoff_ms, memo))
                })
        }
    };
    memo.insert(id.to_string(), ok);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notifications_are_capped_and_counted_without_cloning() {
        let mut repo = MemoryWorkbenchRepository::new();
        for i in 0..600 {
            repo.push_notification(NotificationKind::System, "t", &format!("body {i}"), None);
        }
        let all = repo.list_notifications();
        assert_eq!(all.len(), 500, "通知列表应有上限");
        // 新的在最前，裁掉的是最旧的。
        assert_eq!(all[0].body, "body 599");
        assert_eq!(repo.unread_count(), 500);
        let id = all[0].id.clone();
        repo.dismiss_notification(&id);
        assert_eq!(repo.unread_count(), 499);
    }

    #[test]
    fn tag_count_matches_the_list_without_cloning_it() {
        let mut repo = MemoryWorkbenchRepository::new();
        assert_eq!(repo.tag_count(), 0);
        repo.create_tag("工作");
        repo.create_tag("紧急");
        // 同名重复创建不会多出来一条。
        repo.create_tag("工作");
        assert_eq!(repo.tag_count(), 2);
        assert_eq!(repo.tag_count(), repo.list_tags().len());
    }

    #[test]
    fn pruned_notifications_drop_only_stale_rows() {
        let mut repo = MemoryWorkbenchRepository::new();
        let now = now_ms();
        let day = 24 * 60 * 60 * 1000i64;
        let mut push = |title: &str, age_days: i64, dismissed: bool| {
            let n = repo.push_notification(NotificationKind::System, title, "b", None);
            let stamp = now - age_days * day;
            if let Some(row) = repo.notifications.iter_mut().find(|r| r.id == n.id) {
                row.created_at = stamp;
                row.updated_at = stamp;
                if dismissed {
                    row.status = NotificationStatus::Dismissed;
                }
            }
            n.id
        };
        push("old-dismissed", 10, true);
        let fresh_dismissed = push("fresh-dismissed", 1, true);
        push("old-open", 20, false);
        let very_old_open = push("very-old-open", 40, false);

        assert_eq!(repo.prune_notifications(now), 2);
        let left: Vec<String> = repo
            .list_notifications()
            .into_iter()
            .map(|n| n.title)
            .collect();
        assert!(left.iter().any(|title| title == "fresh-dismissed"));
        assert!(left.iter().any(|title| title == "old-open"));
        assert!(!left.iter().any(|title| title == "old-dismissed"));
        assert!(
            repo.list_notifications()
                .iter()
                .all(|n| n.id != very_old_open)
        );
        assert!(
            repo.list_notifications()
                .iter()
                .any(|n| n.id == fresh_dismissed)
        );
        // 第二次跑没有可扔的了。
        assert_eq!(repo.prune_notifications(now), 0);
    }

    #[test]
    fn snapshot_round_trip() {
        let mut repo = MemoryWorkbenchRepository::new();
        repo.create_task("hello", None);
        let snap = repo.export_snapshot();
        let json = serde_json::to_string(&snap).unwrap();
        let parsed: WorkbenchSnapshot = serde_json::from_str(&json).unwrap();
        let mut repo2 = MemoryWorkbenchRepository::new();
        repo2.import_snapshot(parsed);
        assert_eq!(repo2.list_tasks().len(), 1);
        assert_eq!(repo2.list_tasks()[0].title, "hello");
    }

    #[test]
    fn agent_events_round_trip_and_cap() {
        let mut repo = MemoryWorkbenchRepository::new();
        for i in 0..405 {
            repo.append_agent_event(AgentEvent {
                id: format!("e{i}"),
                thread_id: "th".into(),
                kind: "tool_ran".into(),
                name: "read".into(),
                detail: i.to_string(),
                ok: Some(true),
                duration_ms: None,
                created_at: i,
            });
        }
        repo.append_agent_event(AgentEvent {
            id: "other".into(),
            thread_id: "other".into(),
            kind: "tool_ran".into(),
            name: "read".into(),
            detail: "keep".into(),
            ok: Some(true),
            duration_ms: None,
            created_at: 1,
        });
        let events = repo.agent_events_for_thread("th");
        assert_eq!(events.len(), 400);
        assert_eq!(events[0].detail, "5");
        assert_eq!(events.last().unwrap().detail, "404");
        let snap = repo.export_snapshot();
        let mut repo2 = MemoryWorkbenchRepository::new();
        repo2.import_snapshot(snap);
        assert_eq!(repo2.agent_events_for_thread("other").len(), 1);
        repo2.delete_agent_thread("th");
        assert!(repo2.agent_events_for_thread("th").is_empty());
    }

    #[test]
    fn tasks_timed_and_agent_session_round_trip() {
        let mut repo = MemoryWorkbenchRepository::new();
        repo.create_task("买菜", None);
        let now = now_ms();
        let timed =
            wb_domain::create_timed_task_draft(Some("晨报"), Some("总结今日"), None, Some(now));
        let timed_id = timed.id.clone();
        repo.upsert_timed_task(timed);
        let ws = repo.list_agent_workspaces()[0].id.clone();
        let thread = AgentThread {
            id: "th-keep".into(),
            workspace_id: ws,
            project_id: None,
            title: "持久会话".into(),
            model_ref: wb_domain::BUILTIN_MODEL_REF.into(),
            permission_mode: Default::default(),
            queue_json: None,
            web_url: None,
            archived_at: None,
            pinned_at: None,
            session_todos: vec![wb_domain::AgentSessionTodo {
                id: "1".into(),
                content: "写测试".into(),
                status: "pending".into(),
            }],
            session_goal: Some(wb_domain::AgentSessionGoal {
                objective: "把数据落盘".into(),
                status: "active".into(),
                max_rounds: Some(3),
                rounds_started: 1,
                blocked_after: 3,
            }),
            cwd: Some("D:/work".into()),
            draft: Some("还没发送".into()),
            allowed_commands: Vec::new(),
            created_at: now,
            updated_at: now,
        };
        repo.upsert_agent_thread(thread);
        repo.upsert_agent_message(AgentMessage {
            id: "m-keep".into(),
            thread_id: "th-keep".into(),
            role: wb_domain::AgentRole::User,
            content: "你好".into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at: now,
            duration_ms: None,
        });

        let snap = repo.export_snapshot();
        let json = serde_json::to_string(&snap).unwrap();
        let parsed: crate::snapshot::WorkbenchSnapshot = serde_json::from_str(&json).unwrap();
        let mut restored = MemoryWorkbenchRepository::new();
        restored.import_snapshot(parsed);

        assert_eq!(restored.list_tasks()[0].title, "买菜");
        assert_eq!(restored.get_timed_task(&timed_id).unwrap().title, "晨报");
        assert_eq!(
            restored.get_timed_task(&timed_id).unwrap().command,
            "总结今日"
        );
        let thread = restored.get_agent_thread("th-keep").unwrap();
        assert_eq!(thread.session_todos[0].content, "写测试");
        assert_eq!(
            thread.session_goal.as_ref().unwrap().objective,
            "把数据落盘"
        );
        assert_eq!(thread.cwd.as_deref(), Some("D:/work"));
        assert_eq!(thread.draft.as_deref(), Some("还没发送"));
        assert_eq!(restored.messages_for_thread("th-keep")[0].content, "你好");
    }

    #[test]
    fn timed_runs_follow_the_task() {
        let mut repo = MemoryWorkbenchRepository::new();
        let now = now_ms();
        let task = wb_domain::create_timed_task_draft(Some("晨报"), None, None, Some(now));
        let id = task.id.clone();
        repo.upsert_timed_task(task);
        repo.append_timed_run(TimedRunRecord {
            id: "run-1".into(),
            task_id: id.clone(),
            ran_at: now,
            status: wb_domain::TimedRunOutcome::Executed,
        });
        repo.append_timed_run(TimedRunRecord {
            id: "run-2".into(),
            task_id: id.clone(),
            ran_at: now + 1,
            status: wb_domain::TimedRunOutcome::Skipped,
        });
        let runs = repo.list_timed_runs(&id);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].status, wb_domain::TimedRunOutcome::Skipped);
        let snap = repo.export_snapshot();
        let mut restored = MemoryWorkbenchRepository::new();
        restored.import_snapshot(snap);
        assert_eq!(restored.list_timed_runs(&id).len(), 2);
        restored.delete_timed_task(&id);
        assert!(restored.list_timed_runs(&id).is_empty());
    }

    fn test_message(id: &str, thread: &str, content: &str) -> AgentMessage {
        AgentMessage {
            id: id.into(),
            thread_id: thread.into(),
            role: wb_domain::AgentRole::User,
            content: content.into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at: now_ms(),
            duration_ms: None,
        }
    }

    #[test]
    fn body_search_finds_threads_and_excerpts() {
        let mut repo = MemoryWorkbenchRepository::new();
        repo.upsert_agent_message(test_message("m1", "t1", "今天讨论语音识别方案"));
        repo.upsert_agent_message(test_message("m2", "t1", "另一条不相关的内容"));
        repo.upsert_agent_message(test_message("m3", "t2", "完全不同的主题"));
        repo.upsert_agent_message(test_message("m4", "t3", ""));

        let hits = repo.agent_thread_ids_matching("语音");
        assert!(hits.contains("t1"), "matching thread must be reported");
        assert!(!hits.contains("t2"));
        // Empty messages must not panic or match everything.
        assert!(!hits.contains("t3"));

        let excerpt = repo.agent_message_excerpt("t1", "语音").unwrap();
        assert!(
            excerpt.contains("语音"),
            "excerpt should show the hit: {excerpt}"
        );
        assert!(repo.agent_message_excerpt("t2", "语音").is_none());

        // An empty query must stay cheap and match nothing.
        assert!(repo.agent_thread_ids_matching("").is_empty());
        assert!(repo.agent_message_excerpt("t1", "").is_none());
    }

    #[test]
    fn body_search_is_case_insensitive() {
        let mut repo = MemoryWorkbenchRepository::new();
        repo.upsert_agent_message(test_message("m1", "t1", "Refactor The Parser"));
        assert!(repo.agent_thread_ids_matching("the parser").contains("t1"));
        assert!(repo.agent_thread_ids_matching("THE PARSER").contains("t1"));
    }

    #[test]
    fn body_search_index_invalidates_on_message_changes() {
        let mut repo = MemoryWorkbenchRepository::new();
        repo.upsert_agent_message(test_message("m1", "t1", "alpha needle"));
        assert!(repo.agent_thread_ids_matching("needle").contains("t1"));

        // 改正文：旧命中要消失，新词要能搜到（索引按 serial 重建）。
        repo.upsert_agent_message(test_message("m1", "t1", "alpha haystack"));
        assert!(!repo.agent_thread_ids_matching("needle").contains("t1"));
        assert!(repo.agent_thread_ids_matching("haystack").contains("t1"));
        assert!(
            repo.agent_message_excerpt("t1", "haystack")
                .is_some_and(|e| e.contains("haystack"))
        );

        // 删线程：消息被清掉后不再命中。
        repo.clear_agent_messages("t1");
        assert!(!repo.agent_thread_ids_matching("haystack").contains("t1"));
    }

    #[test]
    fn body_search_index_invalidates_on_import() {
        let mut repo = MemoryWorkbenchRepository::new();
        repo.upsert_agent_message(test_message("m1", "t1", "needle one"));
        assert!(repo.agent_thread_ids_matching("needle").contains("t1"));

        let mut snap = repo.export_snapshot();
        snap.agent_messages = vec![test_message("m2", "t2", "needle two")];
        repo.import_snapshot(snap);
        // import 把 serial 重设成磁盘值，可能与旧索引撞号；必须读到新正文。
        assert!(!repo.agent_thread_ids_matching("needle").contains("t1"));
        assert!(repo.agent_thread_ids_matching("needle").contains("t2"));
    }

    #[test]
    fn clear_agent_messages_drops_queue_and_approvals() {
        let mut repo = MemoryWorkbenchRepository::new();
        let now = now_ms();
        let ws = AgentWorkspace {
            id: "ws1".into(),
            title: "t".into(),
            root_path: None,
            created_at: now,
            updated_at: now,
        };
        repo.upsert_agent_workspace(ws);
        let thread = AgentThread {
            id: "th1".into(),
            workspace_id: "ws1".into(),
            project_id: None,
            title: "会话".into(),
            model_ref: "builtin:workbench/local".into(),
            permission_mode: Default::default(),
            queue_json: Some(r#"["queued"]"#.into()),
            web_url: None,
            archived_at: None,
            pinned_at: None,
            session_todos: Vec::new(),
            session_goal: None,
            cwd: None,
            draft: None,
            allowed_commands: Vec::new(),
            created_at: now,
            updated_at: now,
        };
        repo.upsert_agent_thread(thread);
        repo.upsert_agent_message(AgentMessage {
            id: "m1".into(),
            thread_id: "th1".into(),
            role: wb_domain::AgentRole::User,
            content: "hi".into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at: now,
            duration_ms: None,
        });
        repo.upsert_agent_approval(AgentApproval {
            id: "a1".into(),
            thread_id: "th1".into(),
            tool_call_id: None,
            tool_name: "task_create".into(),
            args_json: "{}".into(),
            summary: "x".into(),
            status: wb_domain::ApprovalStatus::Pending,
            created_at: now,
            resolved_at: None,
        });
        repo.clear_agent_messages("th1");
        assert!(repo.messages_for_thread("th1").is_empty());
        assert!(repo.list_agent_approvals().is_empty());
        let t = repo
            .list_agent_threads()
            .into_iter()
            .find(|t| t.id == "th1")
            .unwrap();
        assert!(t.queue_json.is_none());
    }

    #[test]
    fn truncate_agent_messages_keeps_earlier_turns() {
        let mut repo = MemoryWorkbenchRepository::new();
        let now = now_ms();
        repo.upsert_agent_message(AgentMessage {
            id: "m1".into(),
            thread_id: "th1".into(),
            role: wb_domain::AgentRole::User,
            content: "one".into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at: now,
            duration_ms: None,
        });
        repo.upsert_agent_message(AgentMessage {
            id: "m2".into(),
            thread_id: "th1".into(),
            role: wb_domain::AgentRole::Assistant,
            content: "ok".into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at: now + 1,
            duration_ms: None,
        });
        repo.upsert_agent_message(AgentMessage {
            id: "m3".into(),
            thread_id: "th1".into(),
            role: wb_domain::AgentRole::User,
            content: "two".into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at: now + 2,
            duration_ms: None,
        });
        repo.upsert_agent_message(AgentMessage {
            id: "m4".into(),
            thread_id: "th1".into(),
            role: wb_domain::AgentRole::Assistant,
            content: "fail".into(),
            tool_name: None,
            tool_call_id: None,
            tool_calls_json: None,
            created_at: now + 3,
            duration_ms: None,
        });
        repo.truncate_agent_messages_at("th1", now + 2);
        let left: Vec<_> = repo
            .messages_for_thread("th1")
            .into_iter()
            .map(|m| m.content)
            .collect();
        assert_eq!(left, vec!["one".to_string(), "ok".to_string()]);
    }

    #[test]
    fn manual_order_round_trips_through_snapshot() {
        let mut repo = MemoryWorkbenchRepository::new();
        repo.set_today_order(vec!["b".into(), "a".into()]);
        repo.set_board_order("backlog", vec!["c".into(), "a".into()]);
        // 写同样的顺序不应该再弄脏仓库。
        repo.clear_dirty();
        repo.set_today_order(vec!["b".into(), "a".into()]);
        assert!(!repo.is_dirty());

        let snap = repo.export_snapshot();
        let mut restored = MemoryWorkbenchRepository::new();
        restored.import_snapshot(snap);
        assert_eq!(restored.today_order(), ["b", "a"]);
        assert_eq!(restored.board_order("backlog"), ["c", "a"]);
        assert!(restored.board_order("done").is_empty());
    }

    #[test]
    fn archivable_done_tasks_only_takes_whole_old_subtrees() {
        let mut repo = MemoryWorkbenchRepository::new();
        let cutoff = 10_000;
        let mut done_tree = create_task_draft("旧的已完成", None, None, None);
        done_tree.is_done = true;
        done_tree.done_on = Some(1_000);
        done_tree.updated_at = 1_000;
        repo.upsert_task(done_tree.clone());
        let mut old_child = create_task_draft("旧子任务", Some(&done_tree.id), None, None);
        old_child.parent_id = Some(done_tree.id.clone());
        old_child.is_done = true;
        old_child.done_on = Some(2_000);
        old_child.updated_at = 2_000;
        repo.upsert_task(old_child.clone());

        // 父任务旧、完成，但还有一个刚完成 / 没完成的子任务 → 两代都不收。
        let mut fresh_tree = create_task_draft("父任务", None, None, None);
        fresh_tree.is_done = true;
        fresh_tree.done_on = Some(1_000);
        fresh_tree.updated_at = 1_000;
        repo.upsert_task(fresh_tree.clone());
        let mut open_child = create_task_draft("还没做的", None, None, None);
        open_child.parent_id = Some(fresh_tree.id.clone());
        open_child.updated_at = 500;
        repo.upsert_task(open_child.clone());

        // 最近完成的不收。
        let mut recent = create_task_draft("今天完成", None, None, None);
        recent.is_done = true;
        recent.done_on = Some(50_000);
        recent.updated_at = 50_000;
        repo.upsert_task(recent.clone());

        // 父任务还开着、子任务早就完成：子任务自己可以归档（不要求父任务达标），
        // 删的是子任务自己，父任务不受影响。
        let mut open_parent = create_task_draft("还开着的父任务", None, None, None);
        open_parent.updated_at = 500;
        repo.upsert_task(open_parent.clone());
        let mut old_kid = create_task_draft("早就完成的子任务", None, None, None);
        old_kid.parent_id = Some(open_parent.id.clone());
        old_kid.is_done = true;
        old_kid.done_on = Some(2_000);
        old_kid.updated_at = 2_000;
        repo.upsert_task(old_kid.clone());

        let mut ids: Vec<String> = repo
            .archivable_done_tasks(cutoff)
            .into_iter()
            .map(|t| t.id)
            .collect();
        ids.sort();
        let mut want = vec![
            done_tree.id.clone(),
            old_child.id.clone(),
            old_kid.id.clone(),
        ];
        want.sort();
        assert_eq!(ids, want);
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// §1.4 基线：一次改动触发的「整份快照导出 + 序列化」成本。
    /// 跑法：`cargo test -p wb-store -- --ignored --nocapture bench_`
    #[test]
    #[ignore = "性能基线，用 --ignored 手动跑"]
    fn bench_snapshot_export_and_serialize_5000() {
        let mut repo = MemoryWorkbenchRepository::new();
        let mut created = 0i64;
        for i in 0..5000 {
            created += 1;
            let mut task = create_task_draft(&format!("任务 {i}"), None, None, Some(created));
            task.due_day = Some("2026-12-11".into());
            if i % 10 == 0 {
                task.is_done = true;
            }
            repo.upsert_task(task);
        }
        for i in 0..1000 {
            repo.push_notification(NotificationKind::System, "提醒", &format!("正文 {i}"), None);
        }
        let today_order: Vec<String> = repo
            .list_tasks()
            .iter()
            .take(2000)
            .map(|task| task.id.clone())
            .collect();
        repo.set_today_order(today_order);

        let started = std::time::Instant::now();
        let snapshot = repo.export_snapshot_index_only();
        let export_cost = started.elapsed();

        let started = std::time::Instant::now();
        let json = serde_json::to_string(&snapshot).expect("serialize snapshot");
        let serialize_cost = started.elapsed();

        println!(
            "bench store/5000 tasks + 1000 notifications: export={:?} serialize={:?} bytes={}",
            export_cost,
            serialize_cost,
            json.len()
        );
        assert!(json.len() > 1000);
    }

    /// 墓碑对保存路径的代价：快照要到 4000 条上限才会停，所以测「满额」这一档。
    ///
    /// 关键是不能用「删掉 4000 个任务」来造墓碑 —— 那会把任务集一起变小，
    /// 快照瘦下来的收益会盖掉墓碑的成本，比出来的数是反的。这里用相同的
    /// 5000 个任务，只额外挂 4000 条指向不存在实体的墓碑。
    ///
    /// 跑法：`cargo test -p wb-store --lib --release -- --ignored --nocapture bench_`
    #[test]
    #[ignore = "性能基线，用 --ignored 手动跑"]
    fn bench_tombstones_at_cap() {
        let mut repo = MemoryWorkbenchRepository::new();
        let mut created = 0i64;
        for i in 0..5000 {
            created += 1;
            let mut task = create_task_draft(&format!("任务 {i}"), None, None, Some(created));
            task.due_day = Some("2026-12-11".into());
            repo.upsert_task(task);
        }
        for i in 0..1000 {
            repo.push_notification(NotificationKind::System, "提醒", &format!("正文 {i}"), None);
        }

        let dir = std::env::temp_dir().join(format!("wb-tombstone-bench-{}", now_ms()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let serial = repo.agent_messages_serial();

        // 单次采样会被杀毒与 GC 抖动带偏（首轮跑出过 serialize 1.7ms → 6.8ms 的假差），
        // 所以每项都跑几轮取最小值，与 dev.md 里「用最小值比较」的口径一致。
        let measure = |repo: &MemoryWorkbenchRepository, label: &str, dir: &std::path::Path| {
            const ROUNDS: usize = 5;
            let mut export = std::time::Duration::MAX;
            let mut serialize = std::time::Duration::MAX;
            let mut bytes = 0usize;
            for _ in 0..ROUNDS {
                let started = std::time::Instant::now();
                let snapshot = repo.export_snapshot_index_only();
                export = export.min(started.elapsed());
                let started = std::time::Instant::now();
                let json = serde_json::to_string(&snapshot).expect("serialize snapshot");
                serialize = serialize.min(started.elapsed());
                bytes = json.len();
            }
            let mut save = std::time::Duration::MAX;
            for _ in 0..ROUNDS {
                let started = std::time::Instant::now();
                crate::persist::save_snapshot_into(dir, repo.export_snapshot(), serial)
                    .expect("save snapshot");
                save = save.min(started.elapsed());
            }
            println!(
                "bench store/tombstones {label}: tombstones={} export={:?} serialize={:?} \
                 save={:?} bytes={}（{ROUNDS} 轮最小值）",
                repo.tombstones().len(),
                export,
                serialize,
                save,
                bytes
            );
        };

        measure(&repo, "none", dir.as_path());

        // 每条墓碑单独一个 id，模拟「删过 4000 个不同实体」。
        let started = std::time::Instant::now();
        for i in 0..MAX_TOMBSTONES {
            repo.record_tombstone(wb_domain::TombstoneKind::Task, &format!("ghost-task-{i}"));
        }
        println!(
            "bench store/tombstones fill {} records: {:?}（平均 {:?}/次）",
            MAX_TOMBSTONES,
            started.elapsed(),
            started.elapsed() / MAX_TOMBSTONES as u32
        );

        measure(&repo, "cap", dir.as_path());

        // 到上限之后再删：每次都要 retain 一遍 + 排序裁剪，是最坏情况。
        let started = std::time::Instant::now();
        for i in 0..200 {
            let task = repo.create_task(&format!("临时 {i}"), None);
            repo.delete_task(&task.id);
        }
        println!(
            "bench store/tombstones 200 delete at cap: {:?}（平均 {:?}/次）",
            started.elapsed(),
            started.elapsed() / 200u32
        );

        assert!(repo.tombstones().len() <= MAX_TOMBSTONES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// §下一轮起点① 基线：400 会话 × 8 条消息里搜正文，并模拟命令面板
    /// 对每个命中线程取片段。跑法：`cargo test -p wb-store --lib -- --ignored --nocapture bench_agent_thread_body_search`。
    #[test]
    #[ignore = "性能基线，用 --ignored 手动跑"]
    fn bench_agent_thread_body_search_3200() {
        let mut repo = MemoryWorkbenchRepository::new();
        for t in 0..400 {
            let tid = format!("t{t}");
            for m in 0..8 {
                let body =
                    format!("会话 {t} 的第 {m} 条消息，讨论语音识别与解析器重构方案 needle-token");
                repo.upsert_agent_message(AgentMessage {
                    id: format!("{tid}-m{m}"),
                    thread_id: tid.clone(),
                    role: wb_domain::AgentRole::User,
                    content: body,
                    tool_name: None,
                    tool_call_id: None,
                    tool_calls_json: None,
                    duration_ms: None,
                    created_at: now_ms() + m,
                });
            }
        }
        const ROUNDS: usize = 5;
        let mut best = std::time::Duration::MAX;
        let mut hits = std::collections::HashSet::new();
        for _ in 0..ROUNDS {
            let started = std::time::Instant::now();
            hits = repo.agent_thread_ids_matching("needle-token");
            for id in &hits {
                let _ = repo.agent_message_excerpt(id, "needle-token");
            }
            best = best.min(started.elapsed());
        }
        println!(
            "bench store/agent-thread-body-search 3200 msgs / {} hits: {:?}（{ROUNDS} 轮最小值）",
            hits.len(),
            best
        );
        assert_eq!(hits.len(), 400);
    }
}

/// 墓碑保留期：再久以前的删除，另一台机器上的副本也不太可能还活着，
/// 留着只会让快照变大。
const TOMBSTONE_RETENTION_MS: i64 = 90 * 24 * 60 * 60 * 1000;
/// 硬上限。个人用量下 4000 条足够覆盖三个月内的删除。
const MAX_TOMBSTONES: usize = 4000;

pub(crate) fn prune_tombstones_at(tombstones: Vec<Tombstone>, now: i64) -> Vec<Tombstone> {
    let mut tombstones = tombstones;
    prune_tombstones(&mut tombstones, now);
    tombstones
}

fn prune_tombstones(tombstones: &mut Vec<Tombstone>, now: i64) {
    let cutoff = now - TOMBSTONE_RETENTION_MS;
    tombstones.retain(|t| t.deleted_at >= cutoff);
    if tombstones.len() > MAX_TOMBSTONES {
        tombstones.sort_by_key(|t| t.deleted_at);
        let excess = tombstones.len() - MAX_TOMBSTONES;
        tombstones.drain(..excess);
    }
}
