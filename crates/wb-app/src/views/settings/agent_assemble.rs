//! Agent 设置页组装。

use super::super::model_settings::model_page;
use super::agent::AgentForm;
use super::agent_pages::*;
use super::{SettingsPane, in_section};
use crate::state::AppState;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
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
        mcp_name,
        mcp_command,
        mcp_url,
        mcp_args,
        sub_name,
        sub_desc,
        sub_prompt,
        hook_event,
        hook_title,
        ext_msg,
        skills_msg,
        skill_entries,
    } = form;
    let drafts = super::ext_pages::ExtDrafts {
        mcp_name,
        mcp_command,
        mcp_url,
        mcp_args,
        sub_name,
        sub_desc,
        sub_prompt,
        hook_event,
        hook_title,
    };
    let model_entity = entity.clone();
    let persona_entity = entity.clone();
    let memory_entity = entity.clone();
    let memory_state = state.clone();
    let dirs_entity = entity.clone();
    let ext_entity = entity.clone();
    let ext_state = state.clone();
    let skills_state = state.clone();
    let skills_entity = entity.clone();
    vec![
        in_section(model_page(model_entity), "模型"),
        in_section(
            super::skills::skills_page(skills_state, skills_entity, skills_msg, skill_entries),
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
            "会话扩展",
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
            "会话扩展",
        ),
        in_section(
            super::ext_pages::subagents_page(
                ext_state.clone(),
                &drafts,
                ext_entity.clone(),
                ext_msg.clone(),
            ),
            "会话扩展",
        ),
        in_section(
            super::ext_pages::mcp_page(
                ext_state.clone(),
                &drafts,
                ext_entity.clone(),
                ext_msg.clone(),
            ),
            "会话扩展",
        ),
        in_section(
            super::ext_pages::hooks_page(ext_state, &drafts, ext_entity, ext_msg),
            "会话扩展",
        ),
    ]
}
