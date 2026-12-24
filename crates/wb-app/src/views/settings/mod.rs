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
mod ext_config;
mod ext_pages;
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
    mcp_name: Entity<InputState>,
    mcp_command: Entity<InputState>,
    mcp_url: Entity<InputState>,
    mcp_args: Entity<InputState>,
    sub_name: Entity<InputState>,
    sub_desc: Entity<InputState>,
    sub_prompt: Entity<InputState>,
    hook_event: Entity<InputState>,
    hook_title: Entity<InputState>,
    /// 设置页选中状态：由宿主设置树驱动，组件自身的侧栏已隐藏。
    settings_state: Entity<SettingsState>,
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
    ext_msg: String,
    data_msg: String,
    sync_msg: String,
    skills_msg: String,
    /// 工作台技能目录的最近一次扫描结果。渲染只读这份缓存。
    skill_entries: Vec<wb_host::SkillEntry>,
    skills_started: bool,
    skills_list_gen: u64,
    /// 数据目录状态。渲染只读这份缓存，避免每帧读重定向文件。
    data_dir_status: Option<wb_store::DataDirStatus>,
    data_dir_started: bool,
    data_dir_gen: u64,
}

/// 工作台设置页签（顺序必须与 `SettingsPane::pages()` 返回的 `SettingPage` 一致）。
///
/// 宿主设置树按第三列分组渲染这些页签。`model` 仍留在页列表里对齐下标，
/// 但不进导航：主聊天座位在 Hadron「座位」页。
/// 第三列是中文树分组：工作台 / 外观 / 模型座位 / 会话扩展 / 数据。
pub(crate) const WORKBENCH_SETTINGS_TABS: &[(&str, &str, &str)] = &[
    ("general", "常规", "工作台"),
    ("appearance", "外观", "外观"),
    ("tools", "工具", "工作台"),
    ("notify", "通知", "工作台"),
    ("voice", "语音输入", "工作台"),
    ("data", "数据", "数据"),
    ("model", "模型", "模型座位"),
    ("skills", "工作台技能", "会话扩展"),
    ("plugins", "插件", "会话扩展"),
    ("commands", "命令", "会话扩展"),
    ("personality", "个性化", "会话扩展"),
    ("memory", "记忆", "会话扩展"),
    ("subagents", "子智能体", "会话扩展"),
    ("mcp", "MCP 服务器", "会话扩展"),
    ("hooks", "钩子", "会话扩展"),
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
        self.bootstrap_skills(cx);
        // Device list and file checks must not run on every frame, so they are
        // loaded once when the pane first paints.
        if !self.speech_started {
            self.speech_started = true;
            self.refresh_speech(cx);
        }
        if !self.data_dir_started {
            self.data_dir_started = true;
            self.refresh_data_dir_status(cx);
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
                // 侧栏由宿主设置树承担，这里收起到 0 宽。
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
