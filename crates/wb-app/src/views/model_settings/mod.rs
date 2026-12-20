//! 模型设置里的供应商编辑器：本机 / 自定义列表，以及右侧的连接与模型配置。

mod actions;
mod chrome;
mod detail;
mod dialogs;
mod fetch;
mod helpers;
mod model_form;
mod models;
mod render;

use helpers::*;
use render::render_model_settings;

use super::settings::SettingsPane;
use crate::state::AppState;
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::group_box::GroupBoxVariant;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use model_form::{ModelDraft, fetched_model_caps};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use uuid::Uuid;
use wb_agent::{
    CredentialStore, ProviderStore, load_credentials, load_providers, save_credentials,
    save_providers,
};
use wb_domain::{BUILTIN_MODEL_REF, BUILTIN_PROVIDER_ID, ProviderConfig, ProviderKind};
use wb_host::{list_provider_models, probe_provider_model};

pub(crate) struct ModelEditor {
    state: AppState,
    selected_id: Option<String>,
    renaming: bool,
    key_visible: bool,
    fetching_ids: Vec<String>,
    testing_refs: Vec<String>,
    model_dialog_open: bool,
    message: String,
    name_input: Entity<InputState>,
    base_url_input: Entity<InputState>,
    api_key_input: Entity<InputState>,
    draft: Entity<ModelDraft>,
    providers: ProviderStore,
    credentials: CredentialStore,
}

struct ModelView {
    entity: WeakEntity<SettingsPane>,
    state: AppState,
    selected_id: Option<String>,
    renaming: bool,
    key_visible: bool,
    fetching: bool,
    testing_refs: Vec<String>,
    message: String,
    name_input: Entity<InputState>,
    base_url_input: Entity<InputState>,
    api_key_input: Entity<InputState>,
}

impl ModelEditor {
    pub(crate) fn new(
        state: AppState,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) -> (Self, Vec<Subscription>) {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("供应商名称"));
        let base_url_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://api.example.com/v1"));
        let api_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("输入 API Key")
                .masked(true)
        });
        let pane = cx.weak_entity();
        let draft = cx.new(|cx| ModelDraft::new(pane, window, cx));
        let level_input = draft.read(cx).level.clone();
        let mut editor = Self {
            state,
            selected_id: None,
            renaming: false,
            key_visible: false,
            fetching_ids: Vec::new(),
            testing_refs: Vec::new(),
            model_dialog_open: false,
            message: String::new(),
            name_input,
            base_url_input,
            api_key_input,
            draft,
            providers: ProviderStore::default(),
            credentials: CredentialStore::default(),
        };
        editor.reread();
        editor.selected_id = editor
            .providers
            .providers
            .first()
            .map(|provider| provider.id.clone());
        editor.bind(window, cx);
        let subs = vec![
            cx.subscribe(&editor.base_url_input, |pane, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    pane.model_editor.commit_base_url(cx);
                }
            }),
            cx.subscribe(&editor.api_key_input, |pane, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    pane.model_editor.commit_api_key(cx);
                }
            }),
            cx.subscribe(&editor.name_input, |pane, _, event, cx| {
                if pane.model_editor.renaming
                    && matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                {
                    pane.model_editor.commit_name(cx);
                }
            }),
            cx.subscribe(&level_input, |pane, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    pane.model_editor.draft.update(cx, |draft, cx| {
                        draft.commit_level(cx);
                    });
                }
            }),
        ];
        (editor, subs)
    }

    fn reread(&mut self) {
        self.providers = load_providers();
        self.credentials = load_credentials();
    }

    fn bind(&mut self, window: &mut Window, cx: &mut Context<SettingsPane>) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        let Some(provider) = self
            .providers
            .providers
            .iter()
            .find(|provider| provider.id == id)
        else {
            return;
        };
        let title = provider_title(provider);
        let url = provider.base_url.clone();
        let key = self.credentials.keys.get(&id).cloned().unwrap_or_default();
        let masked = !self.key_visible;
        self.name_input
            .update(cx, |input, cx| input.set_value(title, window, cx));
        self.base_url_input
            .update(cx, |input, cx| input.set_value(url, window, cx));
        self.api_key_input.update(cx, |input, cx| {
            input.set_value(key, window, cx);
            input.set_masked(masked, window, cx);
        });
    }
}

pub(crate) fn model_page(entity: WeakEntity<SettingsPane>) -> SettingPage {
    let hidden = StyleRefinement::default()
        .h(px(0.))
        .min_h(px(0.))
        .max_h(px(0.))
        .p_0()
        .gap_0()
        .border_0()
        .overflow_hidden();
    SettingPage::new("模型")
        .icon(Icon::new(IconName::Cpu))
        .resettable(false)
        .header_style(&hidden)
        .group(
            SettingGroup::new()
                .variant(GroupBoxVariant::Normal)
                .in_nav(false)
                .item(
                    SettingItem::render(move |_, _, cx| render_model_settings(&entity, cx))
                        .keywords([
                            "模型",
                            "供应商",
                            "provider",
                            "Base URL",
                            "API Key",
                            "添加供应商",
                        ]),
                ),
        )
}
