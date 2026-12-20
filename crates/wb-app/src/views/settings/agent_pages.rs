//! Agent 设置页：目录、技能、JSON 与命令说明。

use super::SettingsPane;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

fn dir_page(
    title: &str,
    icon: IconName,
    input: Entity<InputState>,
    dirs_entity: WeakEntity<SettingsPane>,
    button_id: &str,
    label: &str,
    keywords: &'static [&'static str],
) -> SettingPage {
    let title = SharedString::from(title);
    let button_id = SharedString::from(button_id);
    let label = SharedString::from(label);
    SettingPage::new(title).icon(Icon::new(icon)).group(
        SettingGroup::new().item(
            SettingItem::render(move |_, _, _| {
                let input = input.clone();
                let dirs_entity = dirs_entity.clone();
                let button_id = button_id.clone();
                let label = label.clone();
                v_flex().gap_2().child(Input::new(&input)).child(
                    Button::new(button_id)
                        .small()
                        .outline()
                        .label(label)
                        .on_click(move |_, _, cx| {
                            dirs_entity.update(cx, |this, cx| this.save_dirs(cx)).ok();
                        }),
                )
            })
            .keywords(keywords.iter().copied()),
        ),
    )
}

pub(super) fn plugins_page(
    plugins_dirs: Entity<InputState>,
    dirs_entity: WeakEntity<SettingsPane>,
) -> SettingPage {
    dir_page(
        "插件",
        IconName::Folder,
        plugins_dirs,
        dirs_entity,
        "save-plugins",
        "保存插件目录",
        &["插件", "目录"],
    )
}

struct JsonPageSpec {
    title: &'static str,
    icon: IconName,
    input: Entity<InputState>,
    json_entity: WeakEntity<SettingsPane>,
    agent_json_msg: String,
    hint: &'static str,
    button_id: &'static str,
    keywords: &'static [&'static str],
}

fn json_page(spec: JsonPageSpec) -> SettingPage {
    let JsonPageSpec {
        title,
        icon,
        input,
        json_entity,
        agent_json_msg,
        hint,
        button_id,
        keywords,
    } = spec;
    let title = SharedString::from(title);
    let hint = SharedString::from(hint);
    let button_id = SharedString::from(button_id);
    SettingPage::new(title).icon(Icon::new(icon)).group(
        SettingGroup::new().item(
            SettingItem::render(move |_, _, cx| {
                let muted = cx.theme().muted_foreground;
                let input = input.clone();
                let json_entity = json_entity.clone();
                let agent_json_msg = agent_json_msg.clone();
                let hint = hint.clone();
                let button_id = button_id.clone();
                v_flex()
                    .gap_2()
                    .child(div().text_xs().text_color(muted).child(hint))
                    .child(Input::new(&input))
                    .child(
                        h_flex().gap_2().child(
                            Button::new(button_id)
                                .small()
                                .primary()
                                .label("保存")
                                .on_click(move |_, _, cx| {
                                    json_entity
                                        .update(cx, |this, cx| this.save_agent_json(cx))
                                        .ok();
                                }),
                        ),
                    )
                    .when(!agent_json_msg.is_empty(), |col| {
                        col.child(div().text_sm().text_color(muted).child(agent_json_msg))
                    })
            })
            .keywords(keywords.iter().copied()),
        ),
    )
}

pub(super) fn subagents_page(
    input: Entity<InputState>,
    json_entity: WeakEntity<SettingsPane>,
    agent_json_msg: String,
) -> SettingPage {
    json_page(JsonPageSpec {
        title: "子智能体",
        icon: IconName::Bot,
        input,
        json_entity,
        agent_json_msg,
        hint: "子智能体是 JSON 数组。保存时会一并写入 MCP 和 Hooks。",
        button_id: "save-subagents",
        keywords: &["子智能体", "JSON"],
    })
}

pub(super) fn mcp_page(
    input: Entity<InputState>,
    json_entity: WeakEntity<SettingsPane>,
    agent_json_msg: String,
) -> SettingPage {
    json_page(JsonPageSpec {
        title: "MCP 服务器",
        icon: IconName::Globe,
        input,
        json_entity,
        agent_json_msg,
        hint: "MCP 服务器是 JSON 数组。保存时会一并写入子智能体和 Hooks。",
        button_id: "save-mcp",
        keywords: &["MCP", "JSON"],
    })
}

pub(super) fn hooks_page(
    input: Entity<InputState>,
    json_entity: WeakEntity<SettingsPane>,
    agent_json_msg: String,
) -> SettingPage {
    json_page(JsonPageSpec {
        title: "钩子",
        icon: IconName::Settings,
        input,
        json_entity,
        agent_json_msg,
        hint: "Hooks 是 JSON 数组。保存时会一并写入 MCP 和子智能体。",
        button_id: "save-hooks",
        keywords: &["Hooks", "钩子", "JSON"],
    })
}

pub(super) fn commands_page() -> SettingPage {
    SettingPage::new("命令")
        .icon(Icon::new(IconName::SquareTerminal))
        .group(
            SettingGroup::new().item(
                SettingItem::render(|_, _, cx| {
                    let muted = cx.theme().muted_foreground;
                    v_flex()
                        .gap_2()
                        .child("用命令面板跳到页面、任务、会话和笔记。")
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .child("Ctrl+K 或 Ctrl+P 打开命令面板。"),
                        )
                })
                .keywords(["命令", "面板", "Ctrl"]),
            ),
        )
}
