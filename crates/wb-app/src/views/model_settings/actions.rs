//! 供应商选择、增删与连接字段提交。

use super::*;

impl ModelEditor {
    pub(in crate::views::model_settings) fn select(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        if self.selected_id.as_deref() == Some(id.as_str()) {
            return;
        }
        self.selected_id = Some(id);
        self.renaming = false;
        self.key_visible = false;
        self.message.clear();
        self.bind(window, cx);
        cx.notify();
    }

    pub(in crate::views::model_settings) fn reload(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        self.reread();
        let missing = self.selected_id.as_ref().is_some_and(|id| {
            self.providers
                .providers
                .iter()
                .all(|provider| &provider.id != id)
        });
        if missing {
            self.selected_id = self
                .providers
                .providers
                .first()
                .map(|provider| provider.id.clone());
        }
        self.renaming = false;
        self.bind(window, cx);
        self.message = "已重新加载供应商".into();
        cx.notify();
    }

    pub(in crate::views::model_settings) fn add_provider(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        let mut store = load_providers();
        let id = new_provider_id(&store.providers);
        store.providers.push(ProviderConfig {
            id: id.clone(),
            name: "新供应商".into(),
            kind: ProviderKind::OpenaiChatCompletions,
            base_url: String::new(),
            api_key_required: true,
            enabled: true,
            models: serde_json::Map::new(),
        });
        if let Err(err) = save_providers(&store) {
            self.message = format!("添加失败：{err}");
            cx.notify();
            return;
        }
        self.selected_id = Some(id);
        self.renaming = false;
        self.key_visible = false;
        self.message.clear();
        self.bind(window, cx);
        cx.notify();
    }

    pub(in crate::views::model_settings) fn delete_selected(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        let mut store = load_providers();
        let Some(index) = store
            .providers
            .iter()
            .position(|provider| provider.id == id)
        else {
            return;
        };
        if is_local_provider(&store.providers[index]) {
            self.message = "本机供应商不能删除".into();
            cx.notify();
            return;
        }
        store.providers.remove(index);
        if let Err(err) = save_providers(&store) {
            self.message = format!("删除失败：{err}");
            cx.notify();
            return;
        }
        let mut creds = load_credentials();
        creds.keys.remove(&id);
        if let Err(err) = save_credentials(&creds) {
            self.message = format!("供应商已删除，但密钥清理失败：{err}");
        } else {
            self.message = "已删除供应商".into();
        }
        self.selected_id = store
            .providers
            .get(index)
            .or(store.providers.last())
            .map(|provider| provider.id.clone());
        self.renaming = false;
        self.key_visible = false;
        self.bind(window, cx);
        cx.notify();
    }

    pub(in crate::views::model_settings) fn begin_rename(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        if self.selected_is_local() {
            return;
        }
        self.bind(window, cx);
        self.renaming = true;
        self.name_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(in crate::views::model_settings) fn commit_name(&mut self, cx: &mut Context<SettingsPane>) {
        if !self.renaming {
            return;
        }
        let name = self.name_input.read(cx).value().trim().to_string();
        self.renaming = false;
        if name.is_empty() || self.selected_is_local() {
            cx.notify();
            return;
        }
        self.mutate_selected(cx, |provider| provider.name = name);
    }

    pub(in crate::views::model_settings) fn commit_base_url(
        &mut self,
        cx: &mut Context<SettingsPane>,
    ) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        let url = self.base_url_input.read(cx).value().trim().to_string();
        let store = load_providers();
        let Some(provider) = store.providers.iter().find(|provider| provider.id == id) else {
            return;
        };
        if is_local_provider(provider) || provider.base_url == url {
            return;
        }
        self.mutate_selected(cx, |provider| provider.base_url = url);
    }

    pub(in crate::views::model_settings) fn commit_api_key(
        &mut self,
        cx: &mut Context<SettingsPane>,
    ) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        if self.selected_is_local() {
            return;
        }
        let value = self.api_key_input.read(cx).value().trim().to_string();
        let mut creds = load_credentials();
        let current = creds.keys.get(&id).cloned().unwrap_or_default();
        if current == value {
            return;
        }
        if value.is_empty() {
            creds.keys.remove(&id);
        } else {
            creds.keys.insert(id, value);
        }
        if let Err(err) = save_credentials(&creds) {
            self.message = format!("密钥保存失败：{err}");
        }
        cx.notify();
    }

    pub(in crate::views::model_settings) fn toggle_key_visible(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        self.key_visible = !self.key_visible;
        let masked = !self.key_visible;
        self.api_key_input
            .update(cx, |input, cx| input.set_masked(masked, window, cx));
        cx.notify();
    }

    pub(in crate::views::model_settings) fn set_enabled(
        &mut self,
        enabled: bool,
        cx: &mut Context<SettingsPane>,
    ) {
        self.mutate_selected(cx, |provider| provider.enabled = enabled);
    }

    pub(in crate::views::model_settings) fn set_kind(
        &mut self,
        kind: ProviderKind,
        cx: &mut Context<SettingsPane>,
    ) {
        self.mutate_selected(cx, |provider| {
            if !is_local_provider(provider) {
                provider.kind = kind;
            }
        });
    }

    pub(in crate::views::model_settings) fn set_api_key_required(
        &mut self,
        required: bool,
        cx: &mut Context<SettingsPane>,
    ) {
        self.mutate_selected(cx, |provider| provider.api_key_required = required);
    }

    pub(in crate::views::model_settings) fn set_default_model(
        &mut self,
        model_ref: String,
        cx: &mut Context<SettingsPane>,
    ) {
        self.state.with_mut(|inner| {
            inner.prefs.agent.default_model_ref = Some(model_ref);
        });
        self.state.persist_prefs();
        self.message = "已设为新会话的默认模型".into();
        cx.notify();
    }
}
