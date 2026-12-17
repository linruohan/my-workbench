use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use wb_domain::{
    AgentApproval, AgentEvent, AgentMessage, AgentThread, AgentWorkspace, AppNotification, Note,
    Project, ProjectBucket, Tag, Task, TimedRunRecord, TimedTask, Tombstone,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchSnapshot {
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub buckets: HashMap<String, ProjectBucket>,
    #[serde(default)]
    pub today_order: Vec<String>,
    /// 看板每列的手动顺序（列 id → 任务 id）。
    #[serde(default)]
    pub board_order: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub tags: Vec<Tag>,
    #[serde(default)]
    pub task_tags: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub notes: Vec<Note>,
    #[serde(default)]
    pub notifications: Vec<AppNotification>,
    #[serde(default)]
    pub timed_tasks: Vec<TimedTask>,
    #[serde(default)]
    pub timed_runs: Vec<TimedRunRecord>,
    #[serde(default)]
    pub agent_workspaces: Vec<AgentWorkspace>,
    #[serde(default)]
    pub agent_threads: Vec<AgentThread>,
    /// Legacy location for transcripts. New snapshots leave this empty and the
    /// messages live in `agent_messages/<thread>.json` shards; the loader reads
    /// the old `agent_messages.json` too and migrates it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agent_messages: Vec<AgentMessage>,
    #[serde(default)]
    pub agent_approvals: Vec<AgentApproval>,
    #[serde(default)]
    pub agent_events: Vec<AgentEvent>,
    /// 本机删过的实体。合并时只有这条能让「另一台机器上的旧副本」不被带回来；
    /// 过期与超出上限的条目在写入仓库时清理，不进 UI。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tombstones: Vec<Tombstone>,
    /// 保存路径专用：本次需要重写的会话正文分片（线程 id）。不进文件 / 同步格式。
    #[serde(skip)]
    pub dirty_message_threads: Vec<String>,
    /// 保存路径专用：整份重写全部分片（旧单文件迁移 / 失败重试）。不进文件。
    #[serde(skip)]
    pub rewrite_all_messages: bool,
}
