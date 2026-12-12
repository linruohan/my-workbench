use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub is_done: bool,
    #[serde(default)]
    pub done_on: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub project_id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub is_done: bool,
    #[serde(default)]
    pub done_on: Option<i64>,
    #[serde(default)]
    pub due_day: Option<String>,
    #[serde(default)]
    pub due_with_time: Option<i64>,
    #[serde(default)]
    pub deadline_day: Option<String>,
    #[serde(default)]
    pub deadline_with_time: Option<i64>,
    #[serde(default)]
    pub remind_at: Option<i64>,
    #[serde(default)]
    pub deadline_remind_at: Option<i64>,
    #[serde(default)]
    pub time_estimate: i64,
    #[serde(default)]
    pub time_spent: i64,
    #[serde(default)]
    pub time_spent_on_day: HashMap<String, i64>,
    #[serde(default)]
    pub repeat_cfg_id: Option<String>,
    /// 重复任务的完成痕迹：任务本身会滚到下一次，每次勾完在这里留一条
    /// （日期 + 当时的用时）。旧数据没有这个字段，默认空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completion_log: Vec<TaskCompletion>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// One past completion of a repeating task.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskCompletion {
    pub done_at: i64,
    #[serde(default)]
    pub day: String,
    /// 截至这次完成时的累计用时（毫秒），由界面自行做差值。
    #[serde(default)]
    pub time_spent: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub body_md: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimedSchedulePreset {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimedIntervalUnit {
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimedSchedule {
    Once {
        at: i64,
    },
    Preset {
        preset: TimedSchedulePreset,
        #[serde(rename = "atTime")]
        at_time: String,
    },
    Custom {
        every: i64,
        unit: TimedIntervalUnit,
        #[serde(rename = "atTime")]
        at_time: String,
        #[serde(rename = "endMode", default)]
        end_mode: EndMode,
        #[serde(rename = "endDate", default)]
        end_date: Option<String>,
        /// Wall clock of `end_date`. Missing values keep the previous end-of-day cutoff.
        #[serde(rename = "endTime", default)]
        end_time: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EndMode {
    #[default]
    Never,
    OnDate,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimedTask {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub schedule: Option<TimedSchedule>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub last_run_at: Option<i64>,
    #[serde(default)]
    pub next_run_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimedRunOutcome {
    Executed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimedRunRecord {
    pub id: String,
    pub task_id: String,
    pub ran_at: i64,
    pub status: TimedRunOutcome,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppNotification {
    pub id: String,
    pub kind: NotificationKind,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub ref_type: Option<String>,
    #[serde(default)]
    pub ref_id: Option<String>,
    pub fire_at: i64,
    pub status: NotificationStatus,
    #[serde(default)]
    pub snooze_until: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SchedulePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_day: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_with_time: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_day: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_with_time: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remind_at: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_remind_at: Option<Option<i64>>,
}
