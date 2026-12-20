//! 拉取、测试模型，并把结果写回供应商。

use super::*;

impl ModelEditor {
    pub(super) fn fetch_models(&mut self, cx: &mut Context<SettingsPane>) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        if self.fetching_ids.iter().any(|item| item == &id) {
            return;
        }
        let store = load_providers();
        let Some(provider) = store.providers.iter().find(|provider| provider.id == id) else {
            return;
        };
        if is_local_provider(provider) {
            self.message = "本机供应商不需要远程拉取".into();
            cx.notify();
            return;
        }
        let name = provider_title(provider);
        let required = provider.api_key_required;
        let anthropic = provider.kind == ProviderKind::AnthropicMessages;
        let base_url = self.base_url_input.read(cx).value().trim().to_string();
        let key = self.api_key_input.read(cx).value().trim().to_string();
        if base_url.is_empty() {
            self.message = "先填写 Base URL".into();
            cx.notify();
            return;
        }
        if required && key.is_empty() {
            self.message = format!("供应商「{name}」调用前必须有密钥");
            cx.notify();
            return;
        }
        self.commit_base_url(cx);
        self.commit_api_key(cx);
        let key = (!key.is_empty()).then_some(key);
        let proxy = self.state.with(|inner| inner.prefs.http_proxy.clone());
        self.fetching_ids.push(id.clone());
        self.message = format!("正在用「{name}」的接口获取模型…");
        cx.notify();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|err| format!("运行时创建失败：{err}"))?;
                    runtime
                        .block_on(list_provider_models(
                            &base_url,
                            key.as_deref(),
                            proxy.as_deref(),
                            anthropic,
                        ))
                        .map_err(|err| err.to_string())
                })
                .await;
            this.update(cx, |pane, cx| {
                pane.model_editor.fetching_ids.retain(|item| item != &id);
                match fetched {
                    Ok(ids) => pane.model_editor.apply_fetched(&id, ids, cx),
                    Err(err) => {
                        if pane.model_editor.selected_id.as_deref() == Some(id.as_str()) {
                            pane.model_editor.message = format!("获取模型失败：{err}");
                        }
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn test_model(&mut self, model_id: String, cx: &mut Context<SettingsPane>) {
        let Some(provider_id) = self.selected_id.clone() else {
            return;
        };
        let model_ref = format!("{provider_id}/{model_id}");
        if self.testing_refs.iter().any(|item| item == &model_ref) {
            return;
        }
        let store = load_providers();
        let Some(provider) = store
            .providers
            .iter()
            .find(|provider| provider.id == provider_id)
        else {
            return;
        };
        let label = model_label(
            &model_id,
            provider.models.get(&model_id).unwrap_or(&Value::Null),
        );
        if is_local_provider(provider) {
            self.message = format!("本机模型「{label}」无需远程连接");
            cx.notify();
            return;
        }
        let name = provider_title(provider);
        let kind = provider.kind;
        let required = provider.api_key_required;
        let base_url = self.base_url_input.read(cx).value().trim().to_string();
        let key = self.api_key_input.read(cx).value().trim().to_string();
        if base_url.is_empty() {
            self.message = "先填写 Base URL".into();
            cx.notify();
            return;
        }
        if required && key.is_empty() {
            self.message = format!("供应商「{name}」调用前必须有密钥");
            cx.notify();
            return;
        }
        self.commit_base_url(cx);
        self.commit_api_key(cx);
        let key = (!key.is_empty()).then_some(key);
        let proxy = self.state.with(|inner| inner.prefs.http_proxy.clone());
        self.testing_refs.push(model_ref.clone());
        self.message = format!("正在测试「{label}」…");
        cx.notify();
        let provider_id_done = provider_id.clone();
        cx.spawn(async move |this, cx| {
            let probed = cx
                .background_executor()
                .spawn(async move {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|err| format!("运行时创建失败：{err}"))?;
                    runtime
                        .block_on(probe_provider_model(
                            &base_url,
                            key.as_deref(),
                            proxy.as_deref(),
                            kind,
                            &model_id,
                        ))
                        .map_err(|err| err.to_string())
                })
                .await;
            this.update(cx, |pane, cx| {
                pane.model_editor
                    .testing_refs
                    .retain(|item| item != &model_ref);
                if pane.model_editor.selected_id.as_deref() == Some(provider_id_done.as_str()) {
                    pane.model_editor.message = match probed {
                        Ok(()) => format!("模型「{label}」连通正常"),
                        Err(err) => format!("模型「{label}」连通失败：{err}"),
                    };
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn apply_fetched(
        &mut self,
        provider_id: &str,
        ids: Vec<String>,
        cx: &mut Context<SettingsPane>,
    ) {
        if ids.is_empty() {
            self.message = "服务端没有返回模型".into();
            cx.notify();
            return;
        }
        let mut store = load_providers();
        let Some(provider) = store
            .providers
            .iter_mut()
            .find(|provider| provider.id == provider_id)
        else {
            self.message = "供应商已不存在".into();
            cx.notify();
            return;
        };
        let mut added = 0;
        for id in ids {
            if !provider.models.contains_key(&id) {
                provider.models.insert(id.clone(), fetched_model_caps(&id));
                added += 1;
            }
        }
        let total = provider.models.len();
        if let Err(err) = save_providers(&store) {
            self.message = format!("保存失败：{err}");
            cx.notify();
            return;
        }
        if self.selected_id.as_deref() == Some(provider_id) {
            self.message = if added == 0 {
                format!("模型列表已是最新，共 {total} 个")
            } else {
                format!("已添加 {added} 个模型，共 {total} 个")
            };
        }
        cx.notify();
    }
}
