use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use wb_domain::{
    AgentApproval, AgentEvent, AgentMessage, AgentThread, AgentWorkspace, AppNotification, Note,
    Project, ProjectBucket, Tag, Task, TimedRunRecord, TimedTask,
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
    /// messages live in `agent_messages.json`; the loader merges both.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agent_messages: Vec<AgentMessage>,
    #[serde(default)]
    pub agent_approvals: Vec<AgentApproval>,
    #[serde(default)]
    pub agent_events: Vec<AgentEvent>,
}
