use crate::now_ms;
use crate::snapshot::WorkbenchSnapshot;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use wb_domain::{
    AgentApproval, AgentEvent, AgentMessage, AgentThread, AgentWorkspace, AppNotification,
    DEFAULT_AGENT_WORKSPACE_TITLE, INBOX_PROJECT_ID, Note, NotificationKind, NotificationStatus,
    Project, ProjectBucket, Tag, Task, TimedRunRecord, TimedTask, Tombstone, TombstoneKind,
    create_id, create_inbox_project, create_task_draft, mark_task_complete, mark_task_incomplete,
    normalize_task_schedule, try_advance_repeat,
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
        snapshot::prune_tombstones(&mut self.tombstones, now);
        self.touch();
    }

    pub fn tombstones(&self) -> &[Tombstone] {
        &self.tombstones
    }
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

mod agent;
mod messages;
mod notes;
mod projects;
mod snapshot;
mod snapshot_io;
mod tags;
mod tasks;
mod timed;

pub(crate) use snapshot::prune_tombstones_at;

/// 硬上限。个人用量下 4000 条足够覆盖三个月内的删除。
const MAX_TOMBSTONES: usize = 4000;

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
