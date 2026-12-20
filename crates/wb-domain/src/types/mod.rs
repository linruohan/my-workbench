use serde::{Deserialize, Serialize};

pub const INBOX_PROJECT_ID: &str = "inbox";

/// 墓碑：某条实体在本机被删掉，别的设备还不知道。
///
/// 只靠 `updated_at` 合并没法表达「没了」——远端那份还在，合并会把它原样带回来。
/// 所以删除时写一条墓碑，合并时先对两边墓碑取并集，再把「删除时间不早于实体
/// `updated_at`」的实体剔除。实体在删除之后又被编辑过（`updated_at > deleted_at`）
/// 就保留，视为「删了又改回来」。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tombstone {
    pub kind: TombstoneKind,
    pub id: String,
    /// 删除发生的时间。合并比较用，也在清理时判断是否过期。
    pub deleted_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TombstoneKind {
    Task,
    Project,
    Note,
    TimedTask,
    Tag,
    AgentThread,
    AgentWorkspace,
}

impl TombstoneKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Project => "project",
            Self::Note => "note",
            Self::TimedTask => "timed_task",
            Self::Tag => "tag",
            Self::AgentThread => "agent_thread",
            Self::AgentWorkspace => "agent_workspace",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectBucket {
    Active,
    Backlog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderOptionId {
    None,
    AtStart,
    M5,
    M10,
    M15,
    M30,
    H1,
}

impl ReminderOptionId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::AtStart => "at_start",
            Self::M5 => "m5",
            Self::M10 => "m10",
            Self::M15 => "m15",
            Self::M30 => "m30",
            Self::H1 => "h1",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "at_start" => Some(Self::AtStart),
            "m5" => Some(Self::M5),
            "m10" => Some(Self::M10),
            "m15" => Some(Self::M15),
            "m30" => Some(Self::M30),
            "h1" => Some(Self::H1),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    TaskRemind,
    DeadlineRemind,
    EventRemind,
    Agent,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationStatus {
    Pending,
    Delivered,
    Snoozed,
    Dismissed,
    Acted,
}

mod notify;
mod task;
mod timed;

pub use notify::*;
pub use task::*;
pub use timed::*;
