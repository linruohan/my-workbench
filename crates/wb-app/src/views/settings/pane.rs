//! 设置面板构造。

use super::*;

impl SettingsPane {
    pub fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let persona = state
            .with(|s| s.prefs.agent.personality.clone())
            .unwrap_or_default();
        let personality = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Agent 个性化 system 提示")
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
        let (mcp_val, sub_val, hooks_val) = state.with(|s| {
            (
                serde_json::to_string_pretty(&s.prefs.agent.mcp_servers)
                    .unwrap_or_else(|_| "[]".into()),
                serde_json::to_string_pretty(&s.prefs.agent.subagents)
                    .unwrap_or_else(|_| "[]".into()),
                serde_json::to_string_pretty(&s.prefs.agent.hooks).unwrap_or_else(|_| "[]".into()),
            )
        });
        let mcp_json = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("MCP 服务器 JSON 数组")
                .default_value(mcp_val)
        });
        let subagents_json = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("子智能体 JSON 数组")
                .default_value(sub_val)
        });
        let hooks_json = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Hooks JSON 数组")
                .default_value(hooks_val)
        });
        let (model_editor, model_subs) = ModelEditor::new(state.clone(), window, cx);
        let settings_state = cx.new(|cx| SettingsState::new(window, cx));
        // 合并进 hadron 内置页的固定页状态：外观 / 技能 / 模型。
        let appearance_ix = WORKBENCH_SETTINGS_TABS
            .iter()
            .position(|(id, _, _)| *id == "appearance")
            .unwrap_or(1);
        let skills_ix = WORKBENCH_SETTINGS_TABS
            .iter()
            .position(|(id, _, _)| *id == "skills")
            .unwrap_or(7);
        let model_ix = WORKBENCH_SETTINGS_TABS
            .iter()
            .position(|(id, _, _)| *id == "model")
            .unwrap_or(6);
        let appearance_state = cx.new(|cx| {
            let mut state = SettingsState::new(window, cx);
            state.set_selected_index(
                SelectIndex {
                    page_ix: appearance_ix,
                    group_ix: None,
                },
                cx,
            );
            state
        });
        let skills_state = cx.new(|cx| {
            let mut state = SettingsState::new(window, cx);
            state.set_selected_index(
                SelectIndex {
                    page_ix: skills_ix,
                    group_ix: None,
                },
                cx,
            );
            state
        });
        let model_state = cx.new(|cx| {
            let mut state = SettingsState::new(window, cx);
            state.set_selected_index(
                SelectIndex {
                    page_ix: model_ix,
                    group_ix: None,
                },
                cx,
            );
            state
        });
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
            mcp_json,
            subagents_json,
            hooks_json,
            model_editor,
            _model_subs: model_subs,
            settings_state,
            appearance_state,
            skills_state,
            model_state,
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
            agent_json_msg: String::new(),
            data_msg: String::new(),
            sync_msg: String::new(),
            skills_msg: String::new(),
        }
    }
}
