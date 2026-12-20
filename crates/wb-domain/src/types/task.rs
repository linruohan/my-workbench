use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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
