//! 供应商详情头、远端字段与格式菜单。

use super::chrome::{field_label, kind_label};
use super::*;

pub(super) fn detail_header(
    provider: &ProviderConfig,
    view: &ModelView,
    success: Hsla,
) -> impl IntoElement {
    let local = is_local_provider(provider);
    let enabled = provider.enabled;
    let id = provider.id.clone();
    let entity = view.entity.clone();
    let rename_entity = view.entity.clone();
    let menu_entity = view.entity.clone();
    let delete_entity = view.entity.clone();
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            h_flex().min_w_0().gap_3().items_center().child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .when(view.renaming && !local, |row| {
                        row.child(Input::new(&view.name_input).small().w(px(220.)))
                    })
                    .when(!view.renaming || local, |row| {
                        let title = provider_title(provider);
                        row.child(
                            div()
                                .id(SharedString::from(format!("provider-name-{id}")))
                                .max_w(px(280.))
                                .text_base()
                                .font_semibold()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .when(!local, |name| name.cursor_pointer())
                                .child(title)
                                .when(!local, |name| {
                                    name.on_click(move |_, window, cx| {
                                        rename_entity
                                            .update(cx, |pane, cx| {
                                                pane.model_editor.begin_rename(window, cx)
                                            })
                                            .ok();
                                    })
                                }),
                        )
                    })
                    .child({
                        let entity = entity.clone();
                        Switch::new(SharedString::from(format!("provider-on-{id}")))
                            .checked(enabled)
                            .small()
                            .color(success)
                            .accessibility_label("启用供应商")
                            .on_change(move |checked, _, cx| {
                                let enabled = *checked;
                                entity
                                    .update(cx, |pane, cx| {
                                        pane.model_editor.set_enabled(enabled, cx)
                                    })
                                    .ok();
                            })
                    }),
            ),
        )
        .when(!local, |row| {
            row.child(
                Button::new(SharedString::from(format!("provider-menu-{id}")))
                    .ghost()
                    .small()
                    .icon(IconName::Ellipsis)
                    .tooltip("更多")
                    .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                        let rename_entity = menu_entity.clone();
                        let delete_entity = delete_entity.clone();
                        menu.item(PopupMenuItem::new("重命名").on_click(move |_, window, cx| {
                            rename_entity
                                .update(cx, |pane, cx| pane.model_editor.begin_rename(window, cx))
                                .ok();
                        }))
                        .separator()
                        .item(
                            PopupMenuItem::new("删除供应商").on_click(move |_, window, cx| {
                                delete_entity
                                    .update(cx, |pane, cx| {
                                        pane.model_editor.delete_selected(window, cx)
                                    })
                                    .ok();
                            }),
                        )
                    }),
            )
        })
}

pub(super) fn remote_fields(
    provider: &ProviderConfig,
    view: &ModelView,
    muted: Hsla,
) -> impl IntoElement {
    let kind = provider.kind;
    let required = provider.api_key_required;
    let id = provider.id.clone();
    let entity = view.entity.clone();
    let key_entity = view.entity.clone();
    let kind_entity = view.entity.clone();
    v_flex()
        .gap_3()
        .child(field_label("Base URL", muted))
        .child(Input::new(&view.base_url_input).small().w_full())
        .child(field_label("API 格式", muted))
        .child(
            Button::new(SharedString::from(format!("api-kind-{id}")))
                .outline()
                .small()
                .w_full()
                .dropdown_caret(true)
                .label(kind_label(kind))
                .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                    kind_menu(menu, kind, kind_entity.clone())
                }),
        )
        .child(field_label("API Key", muted))
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&view.api_key_input).small().w_full()),
                )
                .child(
                    Button::new(SharedString::from(format!("toggle-key-{id}")))
                        .outline()
                        .small()
                        .label(if view.key_visible { "隐藏" } else { "显示" })
                        .on_click(move |_, window, cx| {
                            key_entity
                                .update(cx, |pane, cx| {
                                    pane.model_editor.toggle_key_visible(window, cx)
                                })
                                .ok();
                        }),
                ),
        )
        .child(
            Checkbox::new(SharedString::from(format!("require-key-{id}")))
                .checked(required)
                .small()
                .label("调用前必须有密钥")
                .on_change(move |checked, _, cx| {
                    let required = *checked;
                    entity
                        .update(cx, |pane, cx| {
                            pane.model_editor.set_api_key_required(required, cx)
                        })
                        .ok();
                }),
        )
}

pub(super) fn kind_menu(
    menu: gpui_kit::component::menu::PopupMenu,
    current: ProviderKind,
    entity: WeakEntity<SettingsPane>,
) -> gpui_kit::component::menu::PopupMenu {
    let choices = [
        ProviderKind::OpenaiChatCompletions,
        ProviderKind::OpenaiResponses,
        ProviderKind::AnthropicMessages,
    ];
    choices.into_iter().fold(menu, |menu, kind| {
        let entity = entity.clone();
        menu.item(
            PopupMenuItem::new(kind_label(kind))
                .checked(kind == current)
                .on_click(move |_, _, cx| {
                    entity
                        .update(cx, |pane, cx| pane.model_editor.set_kind(kind, cx))
                        .ok();
                }),
        )
    })
}
