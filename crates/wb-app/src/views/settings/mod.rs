use super::model_settings::ModelEditor;
use crate::state::{AppNav, AppState};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::group_box::GroupBoxVariant;
use gpui_kit::component::input::InputState;
use gpui_kit::component::setting::{SelectIndex, SettingPage, Settings, SettingsState};
use gpui_kit::component::*;
use gpui_kit::*;
use wb_host::list_system_fonts;

mod about;
mod agent;
mod agent_assemble;
mod agent_pages;
mod appearance;
mod data;
mod data_page;
mod general;
mod notify;
mod pages;
mod pane;
mod skill_rows;
mod skills;
mod tools_dialog;
mod tools_meta;
mod tools_rows;
mod tools_ui;
mod voice;
mod voice_engines;
mod voice_groups;
mod voice_ui;

use agent::AgentForm;
use agent_assemble::agent_pages;
use appearance::appearance_page;
use general::general_page;
use notify::notify_page;
use voice::{VoiceForm, voice_page};

pub struct SettingsPane {
    state: AppState,
    memory_input: Entity<InputState>,
    plugins_dirs: Entity<InputState>,
    personality: Entity<InputState>,
    mcp_json: Entity<InputState>,
    subagents_json: Entity<InputState>,
    hooks_json: Entity<InputState>,
    #[allow(dead_code)]
    pub(crate) model_editor: ModelEditor,
    #[allow(dead_code)]
    _model_subs: Vec<Subscription>,
    /// 设置页选中状态：由 hadron 设置左侧导航驱动，组件自身的侧栏已隐藏。
    settings_state: Entity<SettingsState>,
    /// 固定停在工作台「外观」页的状态（用于合并进 hadron 的 Appearance 页）。
    appearance_state: Entity<SettingsState>,
    /// 固定停在工作台「技能」页的状态（用于合并进 hadron 的 Skills 页）。
    skills_state: Entity<SettingsState>,
    /// 固定停在工作台「模型」页的状态（用于合并进 hadron 的 Providers 页）。
    model_state: Entity<SettingsState>,
    font_count: usize,
    /// System font enumeration stays off the startup path.
    fonts_ready: bool,
    speech_msg: String,
    /// Per-engine status, keyed by engine id.
    speech_statuses: Vec<wb_host::SpeechStatus>,
    /// Engine currently being downloaded (or prepared).
    speech_busy: Option<String>,
    /// Live progress of the running download, when there is one.
    speech_progress: Option<wb_host::DownloadProgress>,
    /// Input devices reported by the audio host.
    speech_devices: Vec<String>,
    /// Whether an engine is already loaded and warm.
    speech_warm: bool,
    /// Guards the one-time device / model scan on first paint.
    speech_started: bool,
    /// True while a background status scan is running.
    speech_scanning: bool,
    tool_catalog: wb_host::ToolCatalog,
    tool_filter: tools_ui::ToolListFilter,
    tools_busy: bool,
    tools_started: bool,
    agent_json_msg: String,
    data_msg: String,
    sync_msg: String,
    skills_msg: String,
}

/// 工作台设置页签（顺序必须与 `SettingsPane::pages()` 返回的 `SettingPage` 一致）。
///
/// 外观、技能、模型会合并进 hadron 内置页，不再单独出现在导航里；其余条目
/// 由 hadron 设置导航按分组渲染，点击某行时把 id 传回来切页。
/// 第三列是中文树分组：工作台 / 外观 / 模型座位 / Agent 扩展 / 数据。
pub(crate) const WORKBENCH_SETTINGS_TABS: &[(&str, &str, &str)] = &[
    ("general", "常规", "工作台"),
    ("appearance", "外观", "外观"),
    ("tools", "工具", "工作台"),
    ("notify", "通知", "工作台"),
    ("voice", "语音输入", "工作台"),
    ("data", "数据", "数据"),
    ("model", "模型", "模型座位"),
    ("skills", "技能", "Agent 扩展"),
    ("plugins", "插件", "Agent 扩展"),
    ("commands", "命令", "Agent 扩展"),
    ("personality", "个性化", "Agent 扩展"),
    ("memory", "记忆", "Agent 扩展"),
    ("subagents", "子智能体", "Agent 扩展"),
    ("mcp", "MCP 服务器", "Agent 扩展"),
    ("hooks", "钩子", "Agent 扩展"),
    ("about", "关于", "工作台"),
];

pub(super) fn poke(entity: &WeakEntity<SettingsPane>, cx: &mut App) {
    entity.update(cx, |_, cx| cx.notify()).ok();
}

pub(super) fn in_section(page: SettingPage, section: &'static str) -> SettingPage {
    page.section(section).resettable(false)
}

impl Render for SettingsPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bootstrap_tools(cx);
        // Device list and file checks must not run on every frame, so they are
        // loaded once when the pane first paints.
        if !self.speech_started {
            self.speech_started = true;
            self.refresh_speech(cx);
        }
        if !self.fonts_ready {
            self.fonts_ready = true;
            cx.spawn(async move |this, cx| {
                let count = cx
                    .background_executor()
                    .spawn(async { list_system_fonts().map(|fonts| fonts.len()).unwrap_or(0) })
                    .await;
                this.update(cx, |this, cx| {
                    this.font_count = count;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        div().size_full().child(
            Settings::new("wb-settings")
                .search_placeholder("搜索设置")
                // 侧栏由 hadron 设置的 WORKBENCH 分组承担，这里收起到 0 宽。
                .sidebar_width(px(0.))
                .sidebar_size_range(px(0.)..px(0.))
                .state(&self.settings_state)
                .with_group_variant(GroupBoxVariant::Fill)
                .leading({
                    let state = self.state.clone();
                    let entity = cx.weak_entity();
                    move |_, cx| {
                        let state = state.clone();
                        let entity = entity.clone();
                        Button::new("settings-back")
                            .ghost()
                            .small()
                            .icon(IconName::ChevronLeft)
                            .label("返回工作区")
                            .text_color(cx.theme().muted_foreground)
                            .on_click(move |_, _, cx| {
                                state.with_mut(|inner| {
                                    let back = inner.nav_before_settings;
                                    inner.nav = if back == AppNav::Settings {
                                        AppNav::Today
                                    } else {
                                        back
                                    };
                                });
                                poke(&entity, cx);
                            })
                    }
                })
                .pages(self.pages(cx)),
        )
    }
}
