//! Agent 设置：个性化、记忆、技能、插件与 JSON 页。

use super::SettingsPane;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use wb_host::{path_is_within, paths_equal};

impl SettingsPane {
    pub(super) fn add_mcp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.mcp_name.read(cx).value().to_string();
        let command = self.mcp_command.read(cx).value().to_string();
        let url = self.mcp_url.read(cx).value().to_string();
        let args = self.mcp_args.read(cx).value().to_string();
        match super::ext_config::mcp_entry(&name, &command, &url, &args) {
            Ok(entry) => {
                let duplicate = self.state.with(|s| {
                    s.prefs
                        .agent
                        .mcp_servers
                        .iter()
                        .any(|item| super::ext_config::same_name(item, &name))
                });
                if duplicate {
                    self.ext_msg = format!("已存在 MCP：{}", name.trim());
                } else {
                    self.state
                        .with_mut(|s| s.prefs.agent.mcp_servers.push(entry));
                    self.state.persist_prefs();
                    self.clear_mcp_drafts(window, cx);
                    self.ext_msg = format!("已添加 MCP {}", name.trim());
                }
            }
            Err(err) => self.ext_msg = err,
        }
        cx.notify();
    }

    pub(super) fn remove_mcp(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if index < s.prefs.agent.mcp_servers.len() {
                s.prefs.agent.mcp_servers.remove(index);
            }
        });
        self.state.persist_prefs();
        self.ext_msg = "已删除 MCP".into();
        cx.notify();
    }

    pub(super) fn add_subagent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.sub_name.read(cx).value().to_string();
        let description = self.sub_desc.read(cx).value().to_string();
        let prompt = self.sub_prompt.read(cx).value().to_string();
        match super::ext_config::subagent_entry(&name, &description, &prompt) {
            Ok(entry) => {
                let duplicate = self.state.with(|s| {
                    s.prefs
                        .agent
                        .subagents
                        .iter()
                        .any(|item| super::ext_config::same_name(item, &name))
                });
                if duplicate {
                    self.ext_msg = format!("已存在子智能体：{}", name.trim());
                } else {
                    self.state.with_mut(|s| s.prefs.agent.subagents.push(entry));
                    self.state.persist_prefs();
                    self.clear_subagent_drafts(window, cx);
                    self.ext_msg = format!("已添加子智能体 {}", name.trim());
                }
            }
            Err(err) => self.ext_msg = err,
        }
        cx.notify();
    }

    pub(super) fn remove_subagent(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if index < s.prefs.agent.subagents.len() {
                s.prefs.agent.subagents.remove(index);
            }
        });
        self.state.persist_prefs();
        self.ext_msg = "已删除子智能体".into();
        cx.notify();
    }

    pub(super) fn add_hook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let event = self.hook_event.read(cx).value().to_string();
        let title = self.hook_title.read(cx).value().to_string();
        match super::ext_config::hook_entry(&event, &title) {
            Ok(entry) => {
                self.state.with_mut(|s| s.prefs.agent.hooks.push(entry));
                self.state.persist_prefs();
                self.clear_hook_drafts(window, cx);
                self.ext_msg = format!("已添加钩子 {}", title.trim());
            }
            Err(err) => self.ext_msg = err,
        }
        cx.notify();
    }

    pub(super) fn remove_hook(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if index < s.prefs.agent.hooks.len() {
                s.prefs.agent.hooks.remove(index);
            }
        });
        self.state.persist_prefs();
        self.ext_msg = "已删除钩子".into();
        cx.notify();
    }

    pub(super) fn set_hook_enabled(&mut self, index: usize, enabled: bool, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if let Some(hook) = s.prefs.agent.hooks.get_mut(index)
                && let Some(object) = hook.as_object_mut()
            {
                object.insert("enabled".into(), serde_json::Value::Bool(enabled));
            }
        });
        self.state.persist_prefs();
        cx.notify();
    }

    fn clear_mcp_drafts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.mcp_name,
            &self.mcp_command,
            &self.mcp_url,
            &self.mcp_args,
        ] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    fn clear_subagent_drafts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.sub_name, &self.sub_desc, &self.sub_prompt] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    fn clear_hook_drafts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.hook_event, &self.hook_title] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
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
            this.skills_msg = "正在检查目录…".into();
            cx.notify();
            cx.spawn(async move |this, cx| {
                let probe = path.clone();
                let is_dir = cx
                    .background_executor()
                    .spawn(async move { probe.is_dir() })
                    .await;
                this.update(cx, |this, cx| {
                    if !is_dir {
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
                    this.state.with_mut(|s| {
                        s.prefs
                            .agent
                            .disabled_skill_dirs
                            .retain(|dir| !paths_equal(dir, &text));
                        s.prefs.agent.skills_dirs.push(text.clone());
                    });
                    this.state.persist_prefs();
                    this.skills_msg = "正在扫描技能目录…".into();
                    this.refresh_skills_in_background(Some(text), cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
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
        self.refresh_skills_in_background(None, cx);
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
    pub(super) mcp_name: Entity<InputState>,
    pub(super) mcp_command: Entity<InputState>,
    pub(super) mcp_url: Entity<InputState>,
    pub(super) mcp_args: Entity<InputState>,
    pub(super) sub_name: Entity<InputState>,
    pub(super) sub_desc: Entity<InputState>,
    pub(super) sub_prompt: Entity<InputState>,
    pub(super) hook_event: Entity<InputState>,
    pub(super) hook_title: Entity<InputState>,
    pub(super) ext_msg: String,
    pub(super) skills_msg: String,
    pub(super) skill_entries: Vec<wb_host::SkillEntry>,
}
