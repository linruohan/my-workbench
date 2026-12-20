//! 供应商下的模型列表与单行操作。

use super::*;

pub(super) fn model_section(
    provider: &ProviderConfig,
    view: &ModelView,
    muted: Hsla,
    border: Hsla,
) -> impl IntoElement {
    let local = is_local_provider(provider);
    let id = provider.id.clone();
    let add_entity = view.entity.clone();
    let fetch_entity = view.entity.clone();
    let mut models: Vec<_> = provider.models.iter().collect();
    models.sort_by(|left, right| left.0.cmp(right.0));
    let default_model = view.state.with(|inner| {
        inner
            .prefs
            .agent
            .default_model_ref
            .clone()
            .unwrap_or_else(|| BUILTIN_MODEL_REF.to_string())
    });

    v_flex()
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_sm().font_semibold().child("模型列表"))
                .when(!local, |row| {
                    let fetch_entity = fetch_entity.clone();
                    let add_entity = add_entity.clone();
                    row.child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new(SharedString::from(format!("fetch-models-{id}")))
                                    .outline()
                                    .small()
                                    .disabled(view.fetching)
                                    .label(if view.fetching {
                                        "获取中…"
                                    } else {
                                        "获取模型"
                                    })
                                    .on_click(move |_, _, cx| {
                                        fetch_entity
                                            .update(cx, |pane, cx| {
                                                pane.model_editor.fetch_models(cx)
                                            })
                                            .ok();
                                    }),
                            )
                            .child(
                                Button::new("add-model")
                                    .outline()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label("添加模型")
                                    .on_click(move |_, window, cx| {
                                        add_entity
                                            .update(cx, |pane, cx| {
                                                pane.model_editor.open_add_model(window, cx)
                                            })
                                            .ok();
                                    }),
                            ),
                    )
                }),
        )
        .when(models.is_empty(), |col| {
            col.child(
                div()
                    .w_full()
                    .py_8()
                    .px_4()
                    .rounded_md()
                    .border_1()
                    .border_dashed()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_sm()
                            .text_center()
                            .text_color(muted)
                            .child("当前没有配置模型，添加模型后可在聊天中使用。"),
                    ),
            )
        })
        .children(models.into_iter().map(|(model_id, caps)| {
            let testing = view
                .testing_refs
                .iter()
                .any(|item| item == &format!("{}/{}", provider.id, model_id));
            model_row(
                provider,
                model_id,
                caps,
                &default_model,
                testing,
                border,
                &view.entity,
            )
        }))
}

pub(super) fn model_row(
    provider: &ProviderConfig,
    model_id: &str,
    caps: &Value,
    default_model: &str,
    testing: bool,
    border: Hsla,
    entity: &WeakEntity<SettingsPane>,
) -> impl IntoElement {
    let local = is_local_provider(provider);
    let model_ref = format!("{}/{}", provider.id, model_id);
    let is_default = model_ref == default_model;
    let label = model_label(model_id, caps);
    let set_entity = entity.clone();
    let remove_entity = entity.clone();
    let edit_entity = entity.clone();
    let test_entity = entity.clone();
    let model_ref_click = model_ref.clone();
    let remove_id = model_id.to_string();
    let edit_id = model_id.to_string();
    let test_id = model_id.to_string();
    h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .px_3()
        .py(px(6.))
        .rounded_md()
        .border_1()
        .border_color(border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label),
        )
        .child(
            Button::new(SharedString::from(format!("test-{model_ref}")))
                .xsmall()
                .ghost()
                .disabled(testing)
                .label(if testing { "测试中…" } else { "测试" })
                .on_click(move |_, _, cx| {
                    let test_id = test_id.clone();
                    test_entity
                        .update(cx, |pane, cx| pane.model_editor.test_model(test_id, cx))
                        .ok();
                }),
        )
        .child(
            Button::new(SharedString::from(format!("edit-{model_ref}")))
                .xsmall()
                .ghost()
                .label("修改")
                .on_click(move |_, window, cx| {
                    let edit_id = edit_id.clone();
                    edit_entity
                        .update(cx, |pane, cx| {
                            pane.model_editor.open_edit_model(edit_id, window, cx)
                        })
                        .ok();
                }),
        )
        .when(is_default, |row| row.child(div().text_xs().child("默认")))
        .when(!is_default, |row| {
            row.child(
                Button::new(SharedString::from(format!("default-{model_ref}")))
                    .xsmall()
                    .ghost()
                    .label("设为默认")
                    .on_click(move |_, _, cx| {
                        let model_ref_click = model_ref_click.clone();
                        set_entity
                            .update(cx, |pane, cx| {
                                pane.model_editor.set_default_model(model_ref_click, cx)
                            })
                            .ok();
                    }),
            )
        })
        .when(!local, |row| {
            row.child(
                Button::new(SharedString::from(format!("remove-{model_ref}")))
                    .xsmall()
                    .ghost()
                    .label("移除")
                    .on_click(move |_, _, cx| {
                        let remove_id = remove_id.clone();
                        remove_entity
                            .update(cx, |pane, cx| pane.model_editor.remove_model(remove_id, cx))
                            .ok();
                    }),
            )
        })
}
