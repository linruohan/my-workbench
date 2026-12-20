//! Agent 设置：个性化、记忆、技能、插件与 JSON 页。

use super::SettingsPane;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use wb_host::{list_skills, path_is_within, paths_equal};

impl SettingsPane {
    pub(super) fn save_agent_json(&mut self, cx: &mut Context<Self>) {
        let mcp_raw = self.mcp_json.read(cx).value().to_string();
        let sub_raw = self.subagents_json.read(cx).value().to_string();
        let hooks_raw = self.hooks_json.read(cx).value().to_string();
        let mcp: Result<Vec<serde_json::Value>, _> = serde_json::from_str(mcp_raw.trim());
        let subs: Result<Vec<serde_json::Value>, _> = serde_json::from_str(sub_raw.trim());
        let hooks: Result<Vec<serde_json::Value>, _> = serde_json::from_str(hooks_raw.trim());
        match (mcp, subs, hooks) {
            (Ok(mcp), Ok(subs), Ok(hooks)) => {
                self.state.with_mut(|s| {
                    s.prefs.agent.mcp_servers = mcp;
                    s.prefs.agent.subagents = subs;
                    s.prefs.agent.hooks = hooks;
                });
                self.state.persist_prefs();
                self.agent_json_msg = "已保存 MCP / 子智能体 / Hooks".into();
            }
            (Err(e), _, _) => self.agent_json_msg = format!("MCP JSON 无效：{e}"),
            (_, Err(e), _) => self.agent_json_msg = format!("子智能体 JSON 无效：{e}"),
            (_, _, Err(e)) => self.agent_json_msg = format!("Hooks JSON 无效：{e}"),
        }
        cx.notify();
    }

    pub(super) fn save_personality(&mut self, cx: &mut Context<Self>) {
        let text = self.personality.read(cx).value().to_string();
        self.state.with_mut(|s| {
            s.prefs.agent.personality = if text.trim().is_empty() {
                None
            } else {
                Some(text.trim().to_string())
            };
        });
        self.state.persist_prefs();
        cx.notify();
    }

    pub(super) fn add_memory(&mut self, cx: &mut Context<Self>) {
        let text = self.memory_input.read(cx).value().to_string();
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.state.with_mut(|s| {
            if !s.prefs.agent.memories.iter().any(|m| m == &text) {
                s.prefs.agent.memories.push(text);
            }
        });
        self.state.persist_prefs();
        cx.notify();
    }

    pub(super) fn remove_memory(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if index < s.prefs.agent.memories.len() {
                s.prefs.agent.memories.remove(index);
            }
        });
        self.state.persist_prefs();
        cx.notify();
    }

    pub(super) fn save_dirs(&mut self, cx: &mut Context<Self>) {
        let plugins = self.plugins_dirs.read(cx).value().to_string();
        let split = |s: &str| -> Vec<String> {
            s.split([';', ','])
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(|x| x.to_string())
                .collect()
        };
        self.state.with_mut(|s| {
            s.prefs.agent.plugins_dirs = split(&plugins);
        });
        self.state.persist_prefs();
        cx.notify();
    }

    pub(super) fn add_skill_dir(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, picked, cx| {
            let Some(path) = picked else {
                return;
            };
            if !path.is_dir() {
                this.skills_msg = "所选路径不是文件夹".into();
                cx.notify();
                return;
            }
            let text = path.display().to_string();
            let duplicate = this.state.with(|s| {
                s.prefs
                    .agent
                    .skills_dirs
                    .iter()
                    .any(|dir| paths_equal(dir, &text))
            });
            if duplicate {
                this.skills_msg = "这个目录已经添加过了".into();
                cx.notify();
                return;
            }
            let found = list_skills(std::slice::from_ref(&text)).len();
            this.state.with_mut(|s| {
                s.prefs
                    .agent
                    .disabled_skill_dirs
                    .retain(|dir| !paths_equal(dir, &text));
                s.prefs.agent.skills_dirs.push(text);
            });
            this.state.persist_prefs();
            this.skills_msg = if found == 0 {
                "已添加，目录中没有发现 SKILL.md".into()
            } else {
                format!("已加载 {found} 个技能")
            };
            cx.notify();
        });
    }

    pub(super) fn remove_skill_dir(&mut self, path: String, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            s.prefs
                .agent
                .skills_dirs
                .retain(|dir| !paths_equal(dir, &path));
            s.prefs
                .agent
                .disabled_skill_dirs
                .retain(|dir| !paths_equal(dir, &path));
            s.prefs
                .agent
                .disabled_skills
                .retain(|skill| !path_is_within(skill, &path));
        });
        self.state.persist_prefs();
        self.skills_msg.clear();
        cx.notify();
    }

    pub(super) fn set_skill_dir_enabled(
        &mut self,
        path: String,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.state.with_mut(|s| {
            s.prefs
                .agent
                .disabled_skill_dirs
                .retain(|dir| !paths_equal(dir, &path));
            if !enabled {
                s.prefs.agent.disabled_skill_dirs.push(path);
            }
        });
        self.state.persist_prefs();
        cx.notify();
    }

    pub(super) fn set_skill_enabled(
        &mut self,
        path: String,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.state.with_mut(|s| {
            s.prefs
                .agent
                .disabled_skills
                .retain(|skill| !paths_equal(skill, &path));
            if !enabled {
                s.prefs.agent.disabled_skills.push(path);
            }
        });
        self.state.persist_prefs();
        cx.notify();
    }
}

pub(super) struct AgentForm {
    pub(super) personality: Entity<InputState>,
    pub(super) memory_input: Entity<InputState>,
    pub(super) plugins_dirs: Entity<InputState>,
    pub(super) mcp_json: Entity<InputState>,
    pub(super) subagents_json: Entity<InputState>,
    pub(super) hooks_json: Entity<InputState>,
    pub(super) agent_json_msg: String,
    pub(super) skills_msg: String,
}
