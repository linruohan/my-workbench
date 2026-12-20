//! Agent 设置页组装。

use super::super::model_settings::model_page;
use super::agent::AgentForm;
use super::agent_pages::*;
use super::{SettingsPane, in_section, poke};
use crate::state::AppState;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::*;

pub(super) fn agent_pages(
    state: AppState,
    entity: WeakEntity<SettingsPane>,
    form: AgentForm,
) -> Vec<SettingPage> {
    let AgentForm {
        personality,
        memory_input,
        plugins_dirs,
        mcp_json,
        subagents_json,
        hooks_json,
        agent_json_msg,
        skills_msg,
    } = form;
    let model_entity = entity.clone();
    let persona_entity = entity.clone();
    let memory_entity = entity.clone();
    let memory_state = state.clone();
    let dirs_entity = entity.clone();
    let json_entity = entity.clone();
    let proxy_read = state.clone();
    let proxy_write = state.clone();
    let proxy_entity = entity.clone();
    let skills_state = state.clone();
    let skills_entity = entity.clone();
    let _ = state;
    vec![
        in_section(
            model_page(model_entity).group(
                SettingGroup::new().title("代理").in_nav(false).item(
                    SettingItem::new(
                        "HTTP 代理",
                        SettingField::input(
                            move |_| {
                                proxy_read
                                    .with(|inner| {
                                        inner.prefs.http_proxy.clone().unwrap_or_default()
                                    })
                                    .into()
                            },
                            move |value: SharedString, cx: &mut App| {
                                proxy_write.with_mut(|inner| {
                                    inner.prefs.http_proxy = if value.trim().is_empty() {
                                        None
                                    } else {
                                        Some(value.trim().to_string())
                                    };
                                });
                                proxy_write.persist_prefs();
                                poke(&proxy_entity, cx);
                            },
                        ),
                    )
                    .description("只影响工作台自己的模型请求，例如拉取供应商列表和子智能体回合。例如 http://127.0.0.1:7890，留空则不走代理。"),
                ),
            ),
            "模型",
        ),
        in_section(
            super::skills::skills_page(skills_state, skills_entity, skills_msg),
            "技能",
        ),
        in_section(
            plugins_page(plugins_dirs.clone(), dirs_entity.clone()),
            "技能",
        ),
        in_section(commands_page(), "技能"),
        in_section(
            SettingPage::new("个性化")
                .icon(Icon::new(IconName::User))
                .group(
                    SettingGroup::new().item(
                        SettingItem::render({
                            let personality = personality.clone();
                            let persona_entity = persona_entity.clone();
                            move |_, _, _| {
                                let personality = personality.clone();
                                let persona_entity = persona_entity.clone();
                                v_flex().gap_2().child(Input::new(&personality)).child(
                                    Button::new("save-persona")
                                        .small()
                                        .label("保存个性化")
                                        .on_click(move |_, _, cx| {
                                            persona_entity
                                                .update(cx, |this, cx| this.save_personality(cx))
                                                .ok();
                                        }),
                                )
                            }
                        })
                        .keywords(["人格", "system", "提示"]),
                    ),
                ),
            "Agent",
        ),
        in_section(
            SettingPage::new("记忆")
                .icon(Icon::new(IconName::BookOpen))
                .group(
                    SettingGroup::new().item(
                        SettingItem::render({
                            let memory_input = memory_input.clone();
                            let memory_entity = memory_entity.clone();
                            let memory_state = memory_state.clone();
                            move |_, _, _cx| {
                                let memories =
                                    memory_state.with(|s| s.prefs.agent.memories.clone());
                                let memory_input = memory_input.clone();
                                let add_entity = memory_entity.clone();
                                v_flex()
                                    .gap_2()
                                    .child(
                                        h_flex().gap_2().child(Input::new(&memory_input)).child(
                                            Button::new("add-mem")
                                                .small()
                                                .primary()
                                                .label("添加记忆")
                                                .on_click(move |_, _, cx| {
                                                    add_entity
                                                        .update(cx, |this, cx| this.add_memory(cx))
                                                        .ok();
                                                }),
                                        ),
                                    )
                                    .children(memories.into_iter().enumerate().map(
                                        |(index, memory)| {
                                            let remove_entity = memory_entity.clone();
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .text_sm()
                                                        .child(format!("{}. {memory}", index + 1)),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "rm-mem-{index}"
                                                    )))
                                                    .xsmall()
                                                    .ghost()
                                                    .label("删除")
                                                    .on_click(move |_, _, cx| {
                                                        remove_entity
                                                            .update(cx, |this, cx| {
                                                                this.remove_memory(index, cx)
                                                            })
                                                            .ok();
                                                    }),
                                                )
                                        },
                                    ))
                            }
                        })
                        .keywords(["记忆", "memory"]),
                    ),
                ),
            "Agent",
        ),
        in_section(
            subagents_page(
                subagents_json.clone(),
                json_entity.clone(),
                agent_json_msg.clone(),
            ),
            "Agent",
        ),
        in_section(
            mcp_page(
                mcp_json.clone(),
                json_entity.clone(),
                agent_json_msg.clone(),
            ),
            "Agent",
        ),
        in_section(
            hooks_page(hooks_json.clone(), json_entity, agent_json_msg),
            "Agent",
        ),
    ]
}
