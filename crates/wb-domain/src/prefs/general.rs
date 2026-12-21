use serde::{Deserialize, Serialize};

/// Workspace the user left open. Entity ids that no longer exist are ignored on load.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UiSession {
    #[serde(default)]
    pub nav: Option<String>,
    /// 旧 Agent 线程现场。主聊天已改走 Hadron 会话，读写时忽略。
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub tag_id: Option<String>,
    #[serde(default)]
    pub timer_task_id: Option<String>,
    /// Last time the running timer was checkpointed into `timeSpent`.
    #[serde(default)]
    pub timer_started_at: Option<i64>,
    /// 界面与 `timer_*` 共用的计时世代。谁改跑表谁加一，另一侧按更大的值吸收。
    #[serde(default)]
    pub timer_revision: u64,
}

/// Local workspace preferences shown on the General settings page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeneralPrefs {
    /// Display name stored on this machine. There is no cloud account.
    #[serde(default = "default_display_name")]
    pub display_name: String,
    /// `system` | `zh-CN` | `en-US`. Interface copy is not fully localized yet.
    #[serde(default = "default_locale")]
    pub locale: String,
    /// `office` | `focus`.
    #[serde(default = "default_interface_mode")]
    pub interface_mode: String,
    /// Suggest today's tasks from the plan. Applies in office mode only.
    #[serde(default)]
    pub proactive_suggestions: bool,
    /// View opened on launch: today, inbox, planner, timed, knowledge, agent.
    #[serde(default = "default_startup_view")]
    pub startup_view: String,
    /// `default` | `maximized` | `remember`. Host window restore is not wired yet.
    #[serde(default = "default_window_restore")]
    pub window_restore: String,
    #[serde(default = "default_true")]
    pub show_empty_hints: bool,
    #[serde(default = "default_true")]
    pub confirm_before_delete: bool,
    /// `monday` | `sunday`.
    #[serde(default = "default_week_start")]
    pub week_starts_on: String,
    /// [`crate::ReminderOptionId`] id used when a task is scheduled with a time.
    #[serde(default = "default_remind")]
    pub default_remind: String,
    #[serde(default = "default_true")]
    pub remember_last_note: bool,
    #[serde(default)]
    pub last_note_path: Option<String>,
    /// `auto` | `bash` | `cmd` | `powershell` | `pwsh` | `alacritty`.
    #[serde(default = "default_terminal_shell")]
    pub terminal_shell: String,
    /// 知识库上次用的显示方式：`live`（左源码右预览）、`source`（只源码）、
    /// `preview`（只预览）。对齐 winc 的 Source / Split / Preview 三态，下次启动沿用。
    #[serde(default = "default_kb_mode")]
    pub kb_mode: String,
}

fn default_display_name() -> String {
    "本地用户".into()
}

fn default_locale() -> String {
    "system".into()
}

fn default_interface_mode() -> String {
    "office".into()
}

fn default_startup_view() -> String {
    "today".into()
}

fn default_window_restore() -> String {
    "default".into()
}

fn default_week_start() -> String {
    "monday".into()
}

fn default_remind() -> String {
    "m15".into()
}

fn default_terminal_shell() -> String {
    "auto".into()
}

impl Default for GeneralPrefs {
    fn default() -> Self {
        Self {
            display_name: default_display_name(),
            locale: default_locale(),
            interface_mode: default_interface_mode(),
            proactive_suggestions: false,
            startup_view: default_startup_view(),
            window_restore: default_window_restore(),
            show_empty_hints: true,
            confirm_before_delete: true,
            week_starts_on: default_week_start(),
            default_remind: default_remind(),
            remember_last_note: true,
            last_note_path: None,
            terminal_shell: default_terminal_shell(),
            kb_mode: default_kb_mode(),
        }
    }
}

fn default_kb_mode() -> String {
    "live".into()
}

fn default_true() -> bool {
    true
}
