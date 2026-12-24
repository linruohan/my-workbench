//! 技能目录与技能条目设置页。

use super::SettingsPane;
use super::skill_rows::{SkillDirRow, SkillEntryRow, skill_dir_row, skill_entry_row};
use crate::state::AppState;
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wb_host::{SkillEntry, paths_equal};

pub(in crate::views::settings) fn skills_page(
    state: AppState,
    entity: WeakEntity<SettingsPane>,
    skills_msg: String,
    skills: Vec<SkillEntry>,
) -> SettingPage {
    SettingPage::new("工作台技能")
        .icon(Icon::new(IconName::Star))
        .group(
            SettingGroup::new().item(
                SettingItem::render(move |_, _, cx| {
                    let muted = cx.theme().muted_foreground;
                    let border = style::hairline(cx);
                    let card = style::hover(cx);
                    let fg = cx.theme().foreground;
                    let accent = cx.theme().success;
                    let radius = cx.theme().radius;
                    let (dirs, disabled_dirs, disabled_skills) = state.with(|s| {
                        (
                            s.prefs.agent.skills_dirs.clone(),
                            s.prefs.agent.disabled_skill_dirs.clone(),
                            s.prefs.agent.disabled_skills.clone(),
                        )
                    });
                    let skills = skills.clone();
                    let enabled_dirs = dirs
                        .iter()
                        .filter(|dir| !disabled_dirs.iter().any(|off| paths_equal(off, dir)))
                        .count();
                    let add_entity = entity.clone();
                    let skills_msg = skills_msg.clone();
                    v_flex()
                        .gap_3()
                        .w_full()
                        .child(
                            div().text_sm().text_color(muted).child(
                                "这里是工作台技能目录，给工作台工具和旧兼容路径用。座位自己的蜂群技能在设置树的「座位技能」页开关。目录本身或子目录内含 SKILL.md 时会被发现。",
                            ),
                        )
                        .child(
                            h_flex()
                                .gap_3()
                                .items_center()
                                .child(
                                    Button::new("add-skill-dir")
                                        .small()
                                        .secondary()
                                        .label("添加技能目录")
                                        .on_click(move |_, _, cx| {
                                            add_entity
                                                .update(cx, |this, cx| this.add_skill_dir(cx))
                                                .ok();
                                        }),
                                )
                                .when(!dirs.is_empty(), |row| {
                                    row.child(
                                        div().text_xs().text_color(muted).child(format!(
                                            "{enabled_dirs} 个目录启用 · 发现 {} 个技能",
                                            skills.len()
                                        )),
                                    )
                                }),
                        )
                        .when(!skills_msg.is_empty(), |col| {
                            col.child(div().text_sm().text_color(muted).child(skills_msg))
                        })
                        .children(dirs.iter().enumerate().map(|(index, dir)| {
                            let count = skills
                                .iter()
                                .filter(|skill| paths_equal(&skill.root, dir))
                                .count();
                            let enabled = !disabled_dirs.iter().any(|off| paths_equal(off, dir));
                            skill_dir_row(SkillDirRow {
                                index,
                                path: dir.clone(),
                                count,
                                enabled,
                                entity: entity.clone(),
                                border,
                                card,
                                fg,
                                muted,
                                accent,
                                radius,
                            })
                        }))
                        .when(!skills.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .pt_2()
                                    .child("已发现技能"),
                            )
                            .children(skills.iter().enumerate().map(|(index, skill)| {
                                let dir_enabled = !disabled_dirs
                                    .iter()
                                    .any(|off| paths_equal(off, &skill.root));
                                let skill_enabled = !disabled_skills
                                    .iter()
                                    .any(|off| paths_equal(off, &skill.path));
                                skill_entry_row(SkillEntryRow {
                                    index,
                                    name: skill.name.clone(),
                                    path: skill.path.clone(),
                                    summary: skill.summary.clone(),
                                    enabled: dir_enabled && skill_enabled,
                                    switch_disabled: !dir_enabled,
                                    entity: entity.clone(),
                                    border,
                                    card,
                                    fg: if dir_enabled { fg } else { muted },
                                    muted,
                                    accent,
                                    radius,
                                })
                            }))
                        })
                })
                .keywords(["技能", "目录", "SKILL", "skill"]),
            ),
        )
}
