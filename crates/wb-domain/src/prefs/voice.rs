use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoicePrefs {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub caps_lock_ptt: bool,
    /// Input device name; `None` means the system default.
    #[serde(default)]
    pub input_device: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AgentPrefs {
    #[serde(default)]
    pub default_model_ref: Option<String>,
    #[serde(default)]
    pub personality: Option<String>,
    #[serde(default)]
    pub memories: Vec<String>,
    #[serde(default)]
    pub skills_dirs: Vec<String>,
    /// Skill directories that stay in the list but are switched off.
    #[serde(default)]
    pub disabled_skill_dirs: Vec<String>,
    /// SKILL.md paths switched off. Short descriptions stay out of the session.
    #[serde(default)]
    pub disabled_skills: Vec<String>,
    #[serde(default)]
    pub plugins_dirs: Vec<String>,
    #[serde(default)]
    pub mcp_servers: Vec<serde_json::Value>,
    #[serde(default)]
    pub subagents: Vec<serde_json::Value>,
    #[serde(default)]
    pub hooks: Vec<serde_json::Value>,
    /// Recent composer submissions, newest last. Capped when written.
    #[serde(default)]
    pub prompt_history: Vec<String>,
}
