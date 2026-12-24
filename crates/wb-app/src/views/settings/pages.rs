//! 设置页组装与工具目录引导。

use super::about::about_page;
use super::data_page::data_page;
use super::*;

impl SettingsPane {
    pub(super) fn bootstrap_tools(&mut self, cx: &mut Context<Self>) {
        if self.tools_started {
            return;
        }
        self.tools_started = true;
        cx.spawn(async move |this, cx| {
            let catalog = cx
                .background_executor()
                .spawn(async { wb_host::read_tool_catalog() })
                .await;
            let fetch_after = !catalog.bootstrapped;
            let need_scan = catalog.scanned_at.is_none();
            this.update(cx, |this, cx| {
                this.tool_catalog = catalog;
                cx.notify();
            })
            .ok();
            if !fetch_after && !need_scan {
                return;
            }
            this.update(cx, |this, cx| {
                this.tools_busy = true;
                cx.notify();
            })
            .ok();
            let (tx, rx) = std::sync::mpsc::channel();
            let worker = cx.background_executor().spawn(async move {
                if need_scan {
                    let _ = tx.send(wb_host::scan_tool_catalog());
                } else {
                    wb_host::clear_tool_busy();
                }
                if fetch_after {
                    let ids = wb_host::tools_pending_fetch();
                    wb_host::acquire_tools(&ids, true, || {
                        let _ = tx.send(wb_host::read_tool_catalog());
                    });
                }
            });
            loop {
                match rx.try_recv() {
                    Ok(catalog) => {
                        this.update(cx, |this, cx| {
                            this.tool_catalog = catalog;
                            cx.notify();
                        })
                        .ok();
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(300))
                            .await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
            worker.await;
            let catalog = cx
                .background_executor()
                .spawn(async { wb_host::read_tool_catalog() })
                .await;
            this.update(cx, |this, cx| {
                this.tool_catalog = catalog;
                this.tools_busy = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn bootstrap_skills(&mut self, cx: &mut Context<Self>) {
        if self.skills_started {
            return;
        }
        self.skills_started = true;
        self.refresh_skills_in_background(None, cx);
    }

    /// 在后台重扫工作台技能目录。`added_dir` 有值时，扫完后按该目录的发现数写提示。
    pub(super) fn refresh_skills_in_background(
        &mut self,
        added_dir: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.skills_list_gen = self.skills_list_gen.wrapping_add(1);
        let generation = self.skills_list_gen;
        let dirs = self.state.with(|s| s.prefs.agent.skills_dirs.clone());
        cx.spawn(async move |this, cx| {
            let skills = cx
                .background_executor()
                .spawn(async move { wb_host::list_skills(&dirs) })
                .await;
            this.update(cx, |this, cx| {
                if this.skills_list_gen != generation {
                    return;
                }
                if let Some(dir) = added_dir {
                    let found = skills
                        .iter()
                        .filter(|skill| wb_host::paths_equal(&skill.root, &dir))
                        .count();
                    this.skills_msg = if found == 0 {
                        "已添加，目录中没有发现 SKILL.md".into()
                    } else {
                        format!("已加载 {found} 个技能")
                    };
                }
                this.skill_entries = skills;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::views::settings) fn scan_tools(&mut self, cx: &mut Context<Self>) {
        if self.tools_busy {
            return;
        }
        self.tools_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let catalog = cx
                .background_executor()
                .spawn(async { wb_host::scan_tool_catalog() })
                .await;
            this.update(cx, |this, cx| {
                this.tool_catalog = catalog;
                this.tools_busy = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::views::settings) fn fetch_tool(
        &mut self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.tools_busy {
            return;
        }
        self.tools_busy = true;
        if let Some(row) = self.tool_catalog.rows.iter_mut().find(|row| row.id == id) {
            row.busy = true;
        }
        cx.notify();
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let catalog = cx
                .background_executor()
                .spawn(async move {
                    wb_host::acquire_tools(&[id], false, || {});
                    wb_host::read_tool_catalog()
                })
                .await;
            this.update(cx, |this, cx| {
                this.tool_catalog = catalog;
                this.tools_busy = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::views::settings) fn set_tool_enabled(
        &mut self,
        id: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        wb_host::set_tool_enabled(id, enabled);
        if let Some(row) = self.tool_catalog.rows.iter_mut().find(|row| row.id == id) {
            row.enabled = enabled;
        }
        cx.notify();
    }
    /// 按页签 id 切换工作台设置页（供宿主设置树调用）。
    pub(crate) fn select_settings_page(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(page_ix) = WORKBENCH_SETTINGS_TABS
            .iter()
            .position(|(id, _, _)| *id == tab_id)
        else {
            return;
        };
        self.settings_state.update(cx, |state, cx| {
            state.set_selected_index(
                SelectIndex {
                    page_ix,
                    group_ix: None,
                },
                cx,
            );
        });
        cx.notify();
    }

    pub(super) fn pages(&self, cx: &mut Context<Self>) -> Vec<SettingPage> {
        let state = self.state.clone();
        let entity = cx.weak_entity();
        let theme_name = cx.theme().theme_name().clone();
        let font_count = self.font_count;
        let data_msg = self.data_msg.clone();
        let sync_msg = self.sync_msg.clone();
        let agent = AgentForm {
            personality: self.personality.clone(),
            memory_input: self.memory_input.clone(),
            plugins_dirs: self.plugins_dirs.clone(),
            mcp_name: self.mcp_name.clone(),
            mcp_command: self.mcp_command.clone(),
            mcp_url: self.mcp_url.clone(),
            mcp_args: self.mcp_args.clone(),
            sub_name: self.sub_name.clone(),
            sub_desc: self.sub_desc.clone(),
            sub_prompt: self.sub_prompt.clone(),
            hook_event: self.hook_event.clone(),
            hook_title: self.hook_title.clone(),
            ext_msg: self.ext_msg.clone(),
            skills_msg: self.skills_msg.clone(),
            skill_entries: self.skill_entries.clone(),
        };

        // 侧栏对齐 Hadron：常规（含外观）→ 执行 → 环境 → 模型 → 技能，
        // 工作台多出来的 Agent 配置和关于页接在后面。
        let mut pages = vec![
            general_page(state.clone(), entity.clone()),
            appearance_page(state.clone(), entity.clone(), theme_name, font_count).section("常规"),
            tools_ui::tools_page(
                entity.clone(),
                self.tool_catalog.clone(),
                self.tool_filter,
                self.tools_busy,
            )
            .section("执行"),
            notify_page(state.clone(), entity.clone()).section("执行"),
            voice_page(
                state.clone(),
                entity.clone(),
                VoiceForm {
                    statuses: self.speech_statuses.clone(),
                    busy: self.speech_busy.clone(),
                    progress: self.speech_progress.clone(),
                    devices: self.speech_devices.clone(),
                    message: self.speech_msg.clone(),
                    warm: self.speech_warm,
                    scanning: self.speech_scanning,
                },
            )
            .section("环境"),
            data_page(
                state.clone(),
                entity.clone(),
                data_msg,
                sync_msg,
                self.data_dir_status.clone(),
            )
            .section("环境"),
        ];
        pages.extend(agent_pages(state, entity, agent));
        pages.push(about_page().section("关于"));
        pages
    }
}
