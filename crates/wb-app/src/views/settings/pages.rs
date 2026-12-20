//! 设置页组装、工具目录引导与合并进 Hadron 的固定页。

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
            let catalog = wb_host::read_tool_catalog();
            this.update(cx, |this, cx| {
                this.tool_catalog = catalog;
                this.tools_busy = false;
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
            cx.background_executor()
                .spawn(async move {
                    wb_host::acquire_tools(&[id], false, || {});
                })
                .await;
            let catalog = wb_host::read_tool_catalog();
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
    /// 按页签 id 切换工作台设置页（供 hadron 设置导航调用）。
    pub(crate) fn select_settings_page(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(page_ix) = WORKBENCH_SETTINGS_TABS
            .iter()
            .position(|(id, _)| *id == tab_id)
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

    /// 渲染工作台设置的某个固定页面（不影响当前选中页），用于合并进 hadron 内置页。
    ///
    /// 页面组件本身是「填满父容器」的布局，放进 hadron 的滚动区时必须给定高度，
    /// 否则会被压成 0 高；页面内容超出时在块内滚动。
    pub(super) fn render_fixed_page(
        &self,
        page: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let (id, state, height) = match page {
            "appearance" => (
                "wb-settings-merged-appearance",
                &self.appearance_state,
                640.,
            ),
            "model" => ("wb-settings-merged-model", &self.model_state, 760.),
            _ => ("wb-settings-merged-skills", &self.skills_state, 640.),
        };
        div()
            .w_full()
            .h(px(height))
            .child(
                Settings::new(id)
                    .sidebar_width(px(0.))
                    .sidebar_size_range(px(0.)..px(0.))
                    .state(state)
                    .with_group_variant(GroupBoxVariant::Fill)
                    .pages(self.pages(cx)),
            )
            .into_any_element()
    }

    /// 生成注入给 hadron 设置的内容：外观、技能、模型分别并进对应内置页。
    pub(crate) fn merged_injected_settings(
        &self,
        cx: &mut Context<Self>,
    ) -> wb_hadron::app::InjectedWorkbenchSettings {
        wb_hadron::app::InjectedWorkbenchSettings {
            page: None,
            merged: vec![
                ("appearance", self.render_fixed_page("appearance", cx)),
                ("skills", self.render_fixed_page("skills", cx)),
                ("providers", self.render_merged_model_page(cx)),
            ],
        }
    }

    fn render_merged_model_page(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        v_flex()
            .w_full()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .child("上面的座位决定主聊天用哪个模型。下面的供应商只给仍走旧回合的子智能体，改这里不会切换当前 Hadron 会话。"),
            )
            .child(self.render_fixed_page("model", cx))
            .into_any_element()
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
            mcp_json: self.mcp_json.clone(),
            subagents_json: self.subagents_json.clone(),
            hooks_json: self.hooks_json.clone(),
            agent_json_msg: self.agent_json_msg.clone(),
            skills_msg: self.skills_msg.clone(),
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
            data_page(state.clone(), entity.clone(), data_msg, sync_msg).section("环境"),
        ];
        pages.extend(agent_pages(state, entity, agent));
        pages.push(about_page().section("关于"));
        pages
    }
}
