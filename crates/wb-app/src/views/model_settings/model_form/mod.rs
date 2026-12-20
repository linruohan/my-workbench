//! 添加 / 编辑模型弹窗：智能配置、上下文、输入类型、能力与推理映射。

use crate::style;
use crate::views::settings::SettingsPane;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

const DEFAULT_CONTEXT: &str = "8192";
const DEFAULT_OUTPUT: &str = "2048";

#[derive(Clone, Copy)]
pub(super) struct ChipColors {
    pub(super) border: Hsla,
    pub(super) primary: Hsla,
    pub(super) on_primary: Hsla,
    pub(super) secondary: Hsla,
}

pub(super) struct ModelDraft {
    pane: WeakEntity<SettingsPane>,
    provider_id: String,
    smart: bool,
    advanced: bool,
    image: bool,
    video: bool,
    pdf: bool,
    structured: bool,
    web_search: bool,
    system_in_chat: bool,
    levels: Vec<String>,
    composing: bool,
    /// 正在编辑的模型 ID。为空表示这次是添加。
    editing_id: Option<String>,
    baseline: Option<Value>,
    error: SharedString,
    pub(super) model_id: Entity<InputState>,
    context: Entity<InputState>,
    output: Entity<InputState>,
    pub(super) level: Entity<InputState>,
    reasoning_map: Entity<TextareaState>,
}

impl ModelDraft {
    pub(super) fn new(
        pane: WeakEntity<SettingsPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let model_id = cx.new(|cx| InputState::new(window, cx).placeholder("模型 ID"));
        let context = cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_CONTEXT));
        let output = cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_OUTPUT));
        let level = cx.new(|cx| InputState::new(window, cx).placeholder("推理等级"));
        let reasoning_map = cx.new(|cx| TextareaState::new(window, cx).rows(4));
        let mut draft = Self {
            pane,
            provider_id: String::new(),
            smart: true,
            advanced: true,
            image: false,
            video: false,
            pdf: false,
            structured: false,
            web_search: false,
            system_in_chat: false,
            levels: Vec::new(),
            composing: false,
            editing_id: None,
            baseline: None,
            error: SharedString::default(),
            model_id,
            context,
            output,
            level,
            reasoning_map,
        };
        draft.reset(window, cx);
        draft
    }

    pub(super) fn is_editing(&self) -> bool {
        self.editing_id.is_some()
    }

    pub(super) fn prepare(
        &mut self,
        provider_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.provider_id = provider_id;
        self.editing_id = None;
        self.baseline = None;
        self.reset(window, cx);
        self.model_id
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(super) fn prepare_edit(
        &mut self,
        provider_id: String,
        model_id: String,
        caps: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.provider_id = provider_id;
        self.editing_id = Some(model_id);
        self.baseline = Some(caps);
        self.reset(window, cx);
        self.model_id
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composing = false;
        self.error = SharedString::default();
        self.level
            .update(cx, |input, cx| input.set_value("", window, cx));
        if let Some(caps) = self.baseline.clone() {
            let model_id = self.editing_id.clone().unwrap_or_default();
            self.apply_caps(&model_id, &caps, window, cx);
            return;
        }
        self.smart = true;
        self.advanced = true;
        self.image = false;
        self.video = false;
        self.pdf = false;
        self.structured = false;
        self.web_search = false;
        self.system_in_chat = false;
        self.levels.clear();
        self.model_id
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.context
            .update(cx, |input, cx| input.set_value(DEFAULT_CONTEXT, window, cx));
        self.output
            .update(cx, |input, cx| input.set_value(DEFAULT_OUTPUT, window, cx));
        self.reasoning_map
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn apply_caps(
        &mut self,
        model_id: &str,
        caps: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.smart = caps.get("smart").and_then(Value::as_bool).unwrap_or(true);
        self.advanced = true;
        self.image = flag(caps, "/input/image");
        self.video = flag(caps, "/input/video");
        self.pdf = flag(caps, "/input/pdf");
        self.structured = flag(caps, "/capabilities/jsonSchema");
        self.web_search = flag(caps, "/capabilities/webSearch");
        self.system_in_chat = flag(caps, "/capabilities/systemMessage");
        self.levels = caps
            .pointer("/reasoning/levels")
            .and_then(Value::as_array)
            .map(|levels| {
                levels
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|level| !level.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let context = caps
            .get("context")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_CONTEXT.parse().unwrap_or(8192));
        let output = caps
            .get("output")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_OUTPUT.parse().unwrap_or(2048));
        let map = caps
            .pointer("/reasoning/map")
            .and_then(Value::as_str)
            .unwrap_or("");
        self.model_id
            .update(cx, |input, cx| input.set_value(model_id, window, cx));
        self.context.update(cx, |input, cx| {
            input.set_value(context.to_string(), window, cx)
        });
        self.output.update(cx, |input, cx| {
            input.set_value(output.to_string(), window, cx)
        });
        self.reasoning_map
            .update(cx, |input, cx| input.set_value(map, window, cx));
    }
}

mod render;
mod save;
mod widgets;
use widgets::*;

pub(super) fn fetched_model_caps(id: &str) -> Value {
    json!({
        "context": 8192,
        "output": 2048,
        "title": id,
        "smart": true,
        "input": { "text": true, "image": false, "video": false, "pdf": false },
        "capabilities": { "jsonSchema": false, "webSearch": false, "systemMessage": false },
        "reasoning": { "levels": [], "map": "" }
    })
}
