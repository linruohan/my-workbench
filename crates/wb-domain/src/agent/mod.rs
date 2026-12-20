use serde::{Deserialize, Serialize};

pub const BUILTIN_PROVIDER_ID: &str = "builtin:workbench";
pub const BUILTIN_MODEL_REF: &str = "builtin:workbench/local";
pub const DEFAULT_AGENT_WORKSPACE_TITLE: &str = "默认工作区";
/// Autonomous goal rounds must reach this before `blocked` is accepted.
pub const DEFAULT_GOAL_BLOCKED_AFTER: u32 = 3;

/// 会话权限阶梯，语义对齐 Hadron 的 ask / write / auto / bypass。
/// 读和纯查询始终直接执行。`confirm`、`session_auto` 是旧存档别名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentPermissionMode {
    /// 改文件、执行命令、破坏性操作都先问。
    #[default]
    #[serde(alias = "confirm")]
    Ask,
    /// 改文件直接执行；命令和破坏性操作先问。
    #[serde(alias = "session_auto")]
    Write,
    /// 改文件直接执行；同一条命令同意过一次后直接执行；破坏性操作先问。
    Auto,
    /// 全部直接执行。
    Bypass,
    /// 只允许读和查询。
    Readonly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    User,
    Assistant,
    Tool,
    System,
}

impl AgentMessage {
    /// Whether this message is a failed tool call.
    ///
    /// A failure is a tool message whose body does not start with "已", or one
    /// whose body mentions a failure keyword. The role check must cover every
    /// keyword too: otherwise a user sentence containing "错误" would be
    /// classified as an error and show up in the errors-only filter.
    pub fn is_tool_error(&self) -> bool {
        if self.role != AgentRole::Tool {
            return false;
        }
        let flagged = ["失败", "错误", "禁止"];
        flagged.iter().any(|k| self.content.contains(k)) || !self.content.starts_with("已")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolEffect {
    None,
    Read,
    /// 改工作区文件或工作台数据。
    Write,
    /// 执行 shell、后台任务或往终端送命令。
    Exec,
    Destructive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolGate {
    Run,
    Ask,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Builtin,
    OpenaiChatCompletions,
    OpenaiResponses,
    AnthropicMessages,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentWorkspace {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub root_path: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Checklist kept with one agent thread (`todo_write` / `todo_list`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionTodo {
    pub id: String,
    pub content: String,
    pub status: String,
}

fn default_goal_status() -> String {
    "active".into()
}

fn default_blocked_after() -> u32 {
    DEFAULT_GOAL_BLOCKED_AFTER
}

/// One goal per agent thread (`create_goal` / `update_goal`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionGoal {
    pub objective: String,
    #[serde(default = "default_goal_status")]
    pub status: String,
    #[serde(default)]
    pub max_rounds: Option<u32>,
    #[serde(default)]
    pub rounds_started: u32,
    #[serde(default = "default_blocked_after")]
    pub blocked_after: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentThread {
    pub id: String,
    pub workspace_id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    pub title: String,
    #[serde(default = "default_model_ref")]
    pub model_ref: String,
    #[serde(default)]
    pub permission_mode: AgentPermissionMode,
    #[serde(default)]
    pub queue_json: Option<String>,
    #[serde(default)]
    pub web_url: Option<String>,
    #[serde(default)]
    pub archived_at: Option<i64>,
    #[serde(default)]
    pub pinned_at: Option<i64>,
    /// Session checklist. Empty stays out of older snapshots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_todos: Vec<AgentSessionTodo>,
    /// Session goal. Missing on threads that never set one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_goal: Option<AgentSessionGoal>,
    /// Working directory for this session's file and shell tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Unsent composer text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    /// Commands already approved while this session is in `Auto`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_commands: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn default_model_ref() -> String {
    BUILTIN_MODEL_REF.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: String,
    pub thread_id: String,
    pub role: AgentRole,
    pub content: String,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub tool_calls_json: Option<String>,
    /// Wall-clock time the tool took, for tool messages.
    #[serde(default)]
    pub duration_ms: Option<u64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentApproval {
    pub id: String,
    pub thread_id: String,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    pub tool_name: String,
    pub args_json: String,
    pub summary: String,
    pub status: ApprovalStatus,
    pub created_at: i64,
    #[serde(default)]
    pub resolved_at: Option<i64>,
}

/// One append-only record for a session: a tool decision, a finished tool, or an approval.
/// Full tool text stays on `AgentMessage`; `detail` is a short ledger line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentEvent {
    pub id: String,
    pub thread_id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    /// Tool wall time, when this line records a finished call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Denied,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    #[serde(rename = "baseURL")]
    pub base_url: String,
    pub api_key_required: bool,
    pub enabled: bool,
    pub models: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub effect: ToolEffect,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlannedCall {
    pub id: String,
    pub name: String,
    pub args: serde_json::Value,
}

mod gate;
mod tools;

pub use gate::*;
pub use tools::*;

#[cfg(test)]
mod tests;
