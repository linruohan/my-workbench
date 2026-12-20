//! 添加 / 编辑模型弹窗与选中供应商改写。

use super::*;

impl ModelEditor {
    pub(super) fn open_add_model(&mut self, window: &mut Window, cx: &mut Context<SettingsPane>) {
        if self.model_dialog_open || self.selected_is_local() {
            return;
        }
        let Some(provider_id) = self.selected_id.clone() else {
            return;
        };
        self.draft.update(cx, |draft, cx| {
            draft.prepare(provider_id, window, cx);
        });
        self.present_model_dialog(window, cx);
    }

    pub(super) fn present_model_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        self.model_dialog_open = true;
        let draft = self.draft.clone();
        let model_id = self.draft.read(cx).model_id.clone();
        let focus_once = Rc::new(Cell::new(true));
        let pane = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, cx| {
            if focus_once.replace(false) {
                model_id.update(cx, |input, cx| input.focus(window, cx));
            }
            let save_draft = draft.clone();
            let reset_draft = draft.clone();
            let close_pane = pane.clone();
            let save_pane = pane.clone();
            let title = if draft.read(cx).is_editing() {
                "编辑模型"
            } else {
                "添加模型"
            };
            dialog
                .title(title)
                .w(px(480.))
                .on_cancel({
                    let close_pane = close_pane.clone();
                    move |_, _, cx| {
                        close_pane
                            .update(cx, |pane, cx| {
                                pane.model_editor.model_dialog_open = false;
                                cx.notify();
                            })
                            .ok();
                        true
                    }
                })
                .child(draft.clone())
                .footer(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            Button::new("reset-model-form")
                                .ghost()
                                .small()
                                .label("重置表单")
                                .on_click(move |_, window, cx| {
                                    reset_draft.update(cx, |draft, cx| {
                                        draft.reset(window, cx);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("cancel-add-model")
                                        .small()
                                        .label("取消")
                                        .on_click({
                                            let close_pane = close_pane.clone();
                                            move |_, window, cx| {
                                                close_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.model_editor.model_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                )
                                .child(
                                    Button::new("save-add-model")
                                        .small()
                                        .primary()
                                        .label("保存")
                                        .on_click(move |_, window, cx| {
                                            let saved =
                                                save_draft.update(cx, |draft, cx| draft.save(cx));
                                            if saved {
                                                save_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.model_editor.model_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                ),
                        ),
                )
        });
    }

    pub(super) fn open_edit_model(
        &mut self,
        model_id: String,
        window: &mut Window,
        cx: &mut Context<SettingsPane>,
    ) {
        if self.model_dialog_open {
            return;
        }
        let Some(provider_id) = self.selected_id.clone() else {
            return;
        };
        let store = load_providers();
        let Some(provider) = store
            .providers
            .iter()
            .find(|provider| provider.id == provider_id)
        else {
            self.message = "供应商已不存在".into();
            cx.notify();
            return;
        };
        let Some(caps) = provider.models.get(&model_id).cloned() else {
            self.message = format!("模型 {model_id} 已不存在");
            cx.notify();
            return;
        };
        self.draft.update(cx, |draft, cx| {
            draft.prepare_edit(provider_id, model_id, caps, window, cx);
        });
        self.present_model_dialog(window, cx);
    }

    pub(super) fn write_model(
        &mut self,
        provider_id: &str,
        previous_id: Option<String>,
        model_id: String,
        caps: Value,
        cx: &mut Context<SettingsPane>,
    ) -> Result<(), String> {
        if model_id.is_empty() {
            return Err("模型 ID 不能为空".into());
        }
        let editing = previous_id.is_some();
        let mut store = load_providers();
        let Some(provider) = store
            .providers
            .iter_mut()
            .find(|provider| provider.id == provider_id)
        else {
            return Err("供应商已不存在".into());
        };
        if !editing && is_local_provider(provider) {
            return Err("本机供应商不能添加远程模型".into());
        }
        if provider.models.contains_key(&model_id)
            && previous_id.as_deref() != Some(model_id.as_str())
        {
            return Err(format!("模型 {model_id} 已在列表中"));
        }
        if let Some(previous) = previous_id
            .as_deref()
            .filter(|previous| *previous != model_id)
        {
            provider.models.remove(previous);
        }
        provider.models.insert(model_id.clone(), caps);
        save_providers(&store).map_err(|err| format!("保存失败：{err}"))?;
        if let Some(previous) = previous_id.filter(|previous| previous != &model_id) {
            let old_ref = format!("{provider_id}/{previous}");
            let new_ref = format!("{provider_id}/{model_id}");
            let changed = self.state.with_mut(|inner| {
                if inner.prefs.agent.default_model_ref.as_deref() == Some(old_ref.as_str()) {
                    inner.prefs.agent.default_model_ref = Some(new_ref);
                    true
                } else {
                    false
                }
            });
            if changed {
                self.state.persist_prefs();
            }
        }
        self.message = if editing {
            format!("已更新模型 {model_id}")
        } else {
            format!("已添加模型 {model_id}")
        };
        cx.notify();
        Ok(())
    }

    pub(super) fn remove_model(&mut self, model_id: String, cx: &mut Context<SettingsPane>) {
        let removed = model_id.clone();
        if self.mutate_selected(cx, |provider| {
            provider.models.remove(&removed);
        }) {
            self.message = format!("已移除模型 {model_id}");
            cx.notify();
        }
    }

    pub(super) fn mutate_selected(
        &mut self,
        cx: &mut Context<SettingsPane>,
        mutate: impl FnOnce(&mut ProviderConfig),
    ) -> bool {
        let Some(id) = self.selected_id.clone() else {
            return false;
        };
        let mut store = load_providers();
        let Some(provider) = store
            .providers
            .iter_mut()
            .find(|provider| provider.id == id)
        else {
            self.message = "供应商不存在，请刷新".into();
            cx.notify();
            return false;
        };
        mutate(provider);
        if let Err(err) = save_providers(&store) {
            self.message = format!("保存失败：{err}");
            cx.notify();
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn selected_is_local(&self) -> bool {
        let Some(id) = self.selected_id.as_deref() else {
            return false;
        };
        load_providers()
            .providers
            .iter()
            .any(|provider| provider.id == id && is_local_provider(provider))
    }
}
