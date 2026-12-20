//! 模型设置页：供应商列表、详情与模型行。

use super::chrome::{status_color, status_dot};
use super::detail::{detail_header, remote_fields};
use super::models::model_section;
use super::*;

pub(super) fn render_model_settings(entity: &WeakEntity<SettingsPane>, cx: &mut App) -> AnyElement {
    let Some(pane) = entity.upgrade() else {
        return v_flex().child("设置不可用").into_any_element();
    };
    let (view, providers, creds) = {
        let pane = pane.read(cx);
        let editor = &pane.model_editor;
        (
            ModelView {
                entity: entity.clone(),
                state: editor.state.clone(),
                selected_id: editor.selected_id.clone(),
                renaming: editor.renaming,
                key_visible: editor.key_visible,
                fetching: editor
                    .selected_id
                    .as_ref()
                    .is_some_and(|id| editor.fetching_ids.iter().any(|item| item == id)),
                testing_refs: editor.testing_refs.clone(),
                message: editor.message.clone(),
                name_input: editor.name_input.clone(),
                base_url_input: editor.base_url_input.clone(),
                api_key_input: editor.api_key_input.clone(),
            },
            editor.providers.providers.clone(),
            editor.credentials.clone(),
        )
    };
    let selected = providers
        .iter()
        .find(|provider| Some(&provider.id) == view.selected_id.as_ref())
        .cloned();
    let border = style::hairline(cx);

    v_flex()
        .w_full()
        .gap_4()
        .child(page_header(&view, cx))
        .child(
            h_flex()
                .w_full()
                .min_h(px(520.))
                .border_1()
                .border_color(border)
                .rounded_lg()
                .overflow_hidden()
                .items_stretch()
                .child(provider_list(&providers, &creds, &view, cx))
                .child(provider_detail(selected.as_ref(), &view, cx)),
        )
        .into_any_element()
}

fn page_header(view: &ModelView, cx: &App) -> impl IntoElement {
    let entity = view.entity.clone();
    let reload_entity = view.entity.clone();
    let muted = cx.theme().muted_foreground;
    h_flex()
        .w_full()
        .items_start()
        .justify_between()
        .gap_3()
        .child(
            v_flex()
                .gap_1()
                .min_w_0()
                .child(div().text_xl().font_semibold().child("子智能体供应商"))
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child("这些供应商只给旧回合的子智能体使用。主聊天的模型在上方座位里改。"),
                ),
        )
        .child(
            h_flex()
                .gap_2()
                .flex_shrink_0()
                .child(
                    Button::new("reload-providers")
                        .outline()
                        .icon(IconName::RefreshCw)
                        .tooltip("重新加载")
                        .on_click(move |_, window, cx| {
                            reload_entity
                                .update(cx, |pane, cx| pane.model_editor.reload(window, cx))
                                .ok();
                        }),
                )
                .child(
                    Button::new("add-provider")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .label("添加供应商")
                        .on_click(move |_, window, cx| {
                            entity
                                .update(cx, |pane, cx| pane.model_editor.add_provider(window, cx))
                                .ok();
                        }),
                ),
        )
}

fn provider_list(
    providers: &[ProviderConfig],
    creds: &wb_agent::CredentialStore,
    view: &ModelView,
    cx: &App,
) -> impl IntoElement {
    let border = style::hairline(cx);
    let local: Vec<_> = providers
        .iter()
        .filter(|provider| is_local_provider(provider))
        .collect();
    let custom: Vec<_> = providers
        .iter()
        .filter(|provider| !is_local_provider(provider))
        .collect();
    v_flex()
        .w(px(232.))
        .flex_shrink_0()
        .h_full()
        .border_r_1()
        .border_color(border)
        .p_2()
        .gap_2()
        .child(provider_section("本机", &local, creds, view, cx, None))
        .child(provider_section(
            "自定义供应商",
            &custom,
            creds,
            view,
            cx,
            Some("还没有自定义供应商"),
        ))
}

fn provider_section(
    title: &str,
    providers: &[&ProviderConfig],
    creds: &wb_agent::CredentialStore,
    view: &ModelView,
    cx: &App,
    empty_hint: Option<&str>,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let hint = empty_hint.map(str::to_string);
    v_flex()
        .gap_1()
        .child(
            div()
                .px_2()
                .pt_1()
                .text_xs()
                .text_color(muted)
                .child(title.to_string()),
        )
        .when(providers.is_empty(), |col| {
            col.when_some(hint, |col, hint| {
                col.child(div().px_2().py_2().text_sm().text_color(muted).child(hint))
            })
        })
        .children(
            providers
                .iter()
                .map(|provider| provider_row(provider, creds, view, cx)),
        )
}

fn provider_row(
    provider: &ProviderConfig,
    creds: &wb_agent::CredentialStore,
    view: &ModelView,
    cx: &App,
) -> impl IntoElement {
    let selected = view.selected_id.as_deref() == Some(provider.id.as_str());
    let accent = cx.theme().accent;
    let has_key = creds
        .keys
        .get(&provider.id)
        .is_some_and(|key| !key.trim().is_empty());
    let color = status_color(provider, has_key, cx);
    let id = provider.id.clone();
    let entity = view.entity.clone();
    h_flex()
        .id(SharedString::from(format!("provider-row-{id}")))
        .w_full()
        .min_w_0()
        .px_2()
        .py(px(6.))
        .gap_2()
        .rounded_md()
        .items_center()
        .cursor_pointer()
        .when(selected, |row| row.bg(accent))
        .when(!selected, |row| {
            row.hover(|row| row.bg(accent.opacity(0.55)))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(provider_title(provider)),
        )
        .child(status_dot(color))
        .on_click(move |_, window, cx| {
            let id = id.clone();
            entity
                .update(cx, |pane, cx| pane.model_editor.select(id, window, cx))
                .ok();
        })
}

fn provider_detail(
    provider: Option<&ProviderConfig>,
    view: &ModelView,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let border = style::hairline(cx);
    let success = cx.theme().success;
    let Some(provider) = provider else {
        return v_flex()
            .flex_1()
            .p_4()
            .child(div().text_sm().text_color(muted).child("选择一个供应商"))
            .into_any_element();
    };
    let local = is_local_provider(provider);
    v_flex()
        .flex_1()
        .min_w_0()
        .p_4()
        .gap_4()
        .child(detail_header(provider, view, success))
        .when(local, |col| {
            col.child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("本机模型直接在这台电脑上回答，不需要 Base URL 和 API Key。"),
            )
        })
        .when(!local, |col| {
            col.child(remote_fields(provider, view, muted))
        })
        .child(model_section(provider, view, muted, border))
        .when(!view.message.is_empty(), |col| {
            let message = view.message.clone();
            col.child(div().text_xs().text_color(muted).child(message))
        })
        .into_any_element()
}
