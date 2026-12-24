//! 设置面板构造。

use super::*;

impl SettingsPane {
    pub fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let persona = state
            .with(|s| s.prefs.agent.personality.clone())
            .unwrap_or_default();
        let personality = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("会话个性化 system 提示")
                .default_value(persona)
        });
        let memory_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("新记忆，回车或点添加"));
        let plugins_val = state.with(|s| s.prefs.agent.plugins_dirs.join(";"));
        let plugins_dirs = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("插件目录，多个用 ; 分隔")
                .default_value(plugins_val)
        });
        let mcp_name = cx.new(|cx| InputState::new(window, cx).placeholder("MCP 名称"));
        let mcp_command =
            cx.new(|cx| InputState::new(window, cx).placeholder("stdio command，例如 npx"));
        let mcp_url =
            cx.new(|cx| InputState::new(window, cx).placeholder("HTTP url，可与 command 二选一"));
        let mcp_args = cx.new(|cx| InputState::new(window, cx).placeholder("参数，空格分隔"));
        let sub_name = cx.new(|cx| InputState::new(window, cx).placeholder("子智能体名称"));
        let sub_desc = cx.new(|cx| InputState::new(window, cx).placeholder("说明"));
        let sub_prompt = cx.new(|cx| InputState::new(window, cx).placeholder("提示词"));
        let hook_event =
            cx.new(|cx| InputState::new(window, cx).placeholder("事件，例如 task_complete"));
        let hook_title = cx.new(|cx| InputState::new(window, cx).placeholder("钩子标题"));
        let settings_state = cx.new(|cx| SettingsState::new(window, cx));
        let font_count = 0;
        // Speech models are scanned after the window is up: hashing a few
        // hundred megabytes here would delay every cold start.
        let speech_msg = String::new();
        let tool_catalog = wb_host::ToolCatalog {
            tools_dir: String::new(),
            scanned_at: None,
            bootstrapped: true,
            rows: Vec::new(),
        };
        Self {
            state,
            memory_input,
            plugins_dirs,
            personality,
            mcp_name,
            mcp_command,
            mcp_url,
            mcp_args,
            sub_name,
            sub_desc,
            sub_prompt,
            hook_event,
            hook_title,
            settings_state,
            font_count,
            fonts_ready: false,
            speech_msg,
            speech_statuses: Vec::new(),
            speech_busy: None,
            speech_progress: None,
            speech_devices: Vec::new(),
            speech_warm: false,
            speech_started: false,
            speech_scanning: false,
            tool_catalog,
            tool_filter: tools_ui::ToolListFilter::All,
            tools_busy: false,
            tools_started: false,
            ext_msg: String::new(),
            data_msg: String::new(),
            sync_msg: String::new(),
            skills_msg: String::new(),
            skill_entries: Vec::new(),
            skills_started: false,
            skills_list_gen: 0,
            data_dir_status: None,
            data_dir_started: false,
            data_dir_gen: 0,
        }
    }
}
