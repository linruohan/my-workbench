//! MCP / 子智能体 / 钩子的列表设置页。

use super::SettingsPane;
use super::ext_config::{json_enabled, json_text, mcp_args_text};
use crate::state::AppState;
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub(super) struct ExtDrafts {
    pub mcp_name: Entity<InputState>,
    pub mcp_command: Entity<InputState>,
    pub mcp_url: Entity<InputState>,
    pub mcp_args: Entity<InputState>,
    pub sub_name: Entity<InputState>,
    pub sub_desc: Entity<InputState>,
    pub sub_prompt: Entity<InputState>,
    pub hook_event: Entity<InputState>,
    pub hook_title: Entity<InputState>,
}

pub(super) fn mcp_page(
    state: AppState,
    drafts: &ExtDrafts,
    entity: WeakEntity<SettingsPane>,
    message: String,
) -> SettingPage {
    let name = drafts.mcp_name.clone();
    let command = drafts.mcp_command.clone();
    let url = drafts.mcp_url.clone();
    let args = drafts.mcp_args.clone();
    SettingPage::new("MCP 服务器")
        .icon(Icon::new(IconName::Globe))
        .group(
            SettingGroup::new().item(
                SettingItem::render(move |_, _, cx| {
                    let muted = cx.theme().muted_foreground;
                    let servers = state.with(|s| s.prefs.agent.mcp_servers.clone());
                    let add_entity = entity.clone();
                    v_flex()
                    .gap_3()
                    .w_full()
                    .child(div().text_sm().text_color(muted).child(
                        "这里登记工作台工具用的 MCP。保存只改这一份名单，不会动子智能体和钩子。",
                    ))
                    .children(servers.iter().enumerate().map(|(index, server)| {
                        mcp_row(index, server, entity.clone(), cx)
                    }))
                    .when(servers.is_empty(), |col| {
                        col.child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .child("还没有 MCP 服务器。可在下面添加 stdio 命令或 HTTP 地址。"),
                        )
                    })
                    .child(Input::new(&name))
                    .child(Input::new(&command))
                    .child(Input::new(&url))
                    .child(Input::new(&args))
                    .child(
                        Button::new("add-mcp")
                            .small()
                            .primary()
                            .label("添加 MCP")
                            .on_click(move |_, window, cx| {
                                add_entity
                                    .update(cx, |this, cx| this.add_mcp(window, cx))
                                    .ok();
                            }),
                    )
                    .when(!message.is_empty(), |col| {
                        col.child(div().text_sm().text_color(muted).child(message.clone()))
                    })
                })
                .keywords(["MCP", "服务器", "stdio"]),
            ),
        )
}

pub(super) fn subagents_page(
    state: AppState,
    drafts: &ExtDrafts,
    entity: WeakEntity<SettingsPane>,
    message: String,
) -> SettingPage {
    let name = drafts.sub_name.clone();
    let desc = drafts.sub_desc.clone();
    let prompt = drafts.sub_prompt.clone();
    SettingPage::new("子智能体")
        .icon(Icon::new(IconName::Bot))
        .group(
            SettingGroup::new().item(
                SettingItem::render(move |_, _, cx| {
                    let muted = cx.theme().muted_foreground;
                    let items = state.with(|s| s.prefs.agent.subagents.clone());
                    let add_entity = entity.clone();
                    v_flex()
                    .gap_3()
                    .w_full()
                    .child(div().text_sm().text_color(muted).child(
                        "子智能体会按这里的名称、说明和提示词启动独立会话。保存只改这一份名单。",
                    ))
                    .children(items.iter().enumerate().map(|(index, item)| {
                        subagent_row(index, item, entity.clone(), cx)
                    }))
                    .when(items.is_empty(), |col| {
                        col.child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .child("还没有子智能体。可在下面添加名称、说明和提示词。"),
                        )
                    })
                    .child(Input::new(&name))
                    .child(Input::new(&desc))
                    .child(Input::new(&prompt))
                    .child(
                        Button::new("add-subagent")
                            .small()
                            .primary()
                            .label("添加子智能体")
                            .on_click(move |_, window, cx| {
                                add_entity
                                    .update(cx, |this, cx| this.add_subagent(window, cx))
                                    .ok();
                            }),
                    )
                    .when(!message.is_empty(), |col| {
                        col.child(div().text_sm().text_color(muted).child(message.clone()))
                    })
                })
                .keywords(["子智能体", "prompt"]),
            ),
        )
}

pub(super) fn hooks_page(
    state: AppState,
    drafts: &ExtDrafts,
    entity: WeakEntity<SettingsPane>,
    message: String,
) -> SettingPage {
    let event = drafts.hook_event.clone();
    let title = drafts.hook_title.clone();
    SettingPage::new("钩子")
        .icon(Icon::new(IconName::Settings))
        .group(
            SettingGroup::new().item(
                SettingItem::render(move |_, _, cx| {
                    let muted = cx.theme().muted_foreground;
                    let items = state.with(|s| s.prefs.agent.hooks.clone());
                    let add_entity = entity.clone();
                    v_flex()
                        .gap_3()
                        .w_full()
                        .child(
                            div().text_sm().text_color(muted).child(
                                "钩子按事件触发。保存只改这一份名单，不会动 MCP 和子智能体。",
                            ),
                        )
                        .children(
                            items
                                .iter()
                                .enumerate()
                                .map(|(index, item)| hook_row(index, item, entity.clone(), cx)),
                        )
                        .when(items.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_sm()
                                    .text_color(muted)
                                    .child("还没有钩子。可在下面添加事件和标题。"),
                            )
                        })
                        .child(Input::new(&event))
                        .child(Input::new(&title))
                        .child(
                            Button::new("add-hook")
                                .small()
                                .primary()
                                .label("添加钩子")
                                .on_click(move |_, window, cx| {
                                    add_entity
                                        .update(cx, |this, cx| this.add_hook(window, cx))
                                        .ok();
                                }),
                        )
                        .when(!message.is_empty(), |col| {
                            col.child(div().text_sm().text_color(muted).child(message.clone()))
                        })
                })
                .keywords(["钩子", "Hooks", "事件"]),
            ),
        )
}

fn mcp_row(
    index: usize,
    server: &serde_json::Value,
    entity: WeakEntity<SettingsPane>,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let name = json_text(server, &["name", "id"]);
    let command = json_text(server, &["command"]);
    let url = json_text(server, &["url"]);
    let args = mcp_args_text(server);
    let endpoint = if !command.is_empty() {
        if args.is_empty() {
            command
        } else {
            format!("{command} {args}")
        }
    } else if !url.is_empty() {
        url
    } else {
        "未填写 command 或 url".into()
    };
    list_row(
        ListRow {
            id: format!("mcp-row-{index}"),
            title: if name.is_empty() {
                format!("MCP {}", index + 1)
            } else {
                name
            },
            detail: endpoint,
            toggle: None,
            action: remove_button("mcp", index, entity, move |this, cx| {
                this.remove_mcp(index, cx)
            }),
            muted,
        },
        cx,
    )
}

fn subagent_row(
    index: usize,
    item: &serde_json::Value,
    entity: WeakEntity<SettingsPane>,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let name = json_text(item, &["name"]);
    let desc = json_text(item, &["description"]);
    list_row(
        ListRow {
            id: format!("subagent-row-{index}"),
            title: if name.is_empty() {
                format!("子智能体 {}", index + 1)
            } else {
                name
            },
            detail: if desc.is_empty() {
                "无说明".into()
            } else {
                desc
            },
            toggle: None,
            action: remove_button("subagent", index, entity, move |this, cx| {
                this.remove_subagent(index, cx)
            }),
            muted,
        },
        cx,
    )
}

fn hook_row(
    index: usize,
    item: &serde_json::Value,
    entity: WeakEntity<SettingsPane>,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let event = json_text(item, &["event"]);
    let title = json_text(item, &["title"]);
    let enabled = json_enabled(item);
    let toggle_entity = entity.clone();
    list_row(
        ListRow {
            id: format!("hook-row-{index}"),
            title: if title.is_empty() {
                format!("钩子 {}", index + 1)
            } else {
                title
            },
            detail: if event.is_empty() {
                "未填写事件".into()
            } else {
                event
            },
            toggle: Some(
                Switch::new(SharedString::from(format!("hook-enabled-{index}")))
                    .small()
                    .checked(enabled)
                    .accessibility_label("启用钩子")
                    .on_click(move |checked, _, cx| {
                        let enabled = *checked;
                        toggle_entity
                            .update(cx, |this, cx| this.set_hook_enabled(index, enabled, cx))
                            .ok();
                    })
                    .into_any_element(),
            ),
            action: remove_button("hook", index, entity, move |this, cx| {
                this.remove_hook(index, cx)
            }),
            muted,
        },
        cx,
    )
}

struct ListRow {
    id: String,
    title: String,
    detail: String,
    toggle: Option<AnyElement>,
    action: AnyElement,
    muted: Hsla,
}

fn remove_button(
    kind: &str,
    index: usize,
    entity: WeakEntity<SettingsPane>,
    on_remove: impl Fn(&mut SettingsPane, &mut Context<SettingsPane>) + 'static,
) -> AnyElement {
    Button::new(SharedString::from(format!("rm-{kind}-{index}")))
        .xsmall()
        .ghost()
        .label("删除")
        .on_click(move |_, _, cx| {
            entity.update(cx, |this, cx| on_remove(this, cx)).ok();
        })
        .into_any_element()
}

fn list_row(row: ListRow, cx: &App) -> impl IntoElement {
    let ListRow {
        id,
        title,
        detail,
        toggle,
        action,
        muted,
    } = row;
    let border = style::hairline(cx);
    let card = style::hover(cx);
    let radius = cx.theme().radius;
    h_flex()
        .id(SharedString::from(id.clone()))
        .w_full()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .hover(|row| row.bg(card))
        .child(
            v_flex()
                .flex_1()
                .overflow_hidden()
                .child(div().text_sm().font_semibold().child(title))
                .child(div().text_xs().text_color(muted).child(detail)),
        )
        .when_some(toggle, |row, toggle| row.child(toggle))
        .child(action)
}
