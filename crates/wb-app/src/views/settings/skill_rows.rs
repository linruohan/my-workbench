//! 技能目录行与技能条目行。

use super::SettingsPane;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::*;

pub(super) struct SkillDirRow {
    pub(super) index: usize,
    pub(super) path: String,
    pub(super) count: usize,
    pub(super) enabled: bool,
    pub(super) entity: WeakEntity<SettingsPane>,
    pub(super) border: Hsla,
    pub(super) card: Hsla,
    pub(super) fg: Hsla,
    pub(super) muted: Hsla,
    pub(super) accent: Hsla,
    pub(super) radius: Pixels,
}

pub(super) fn skill_dir_row(row: SkillDirRow) -> impl IntoElement {
    let SkillDirRow {
        index,
        path,
        count,
        enabled,
        entity,
        border,
        card,
        fg,
        muted,
        accent,
        radius,
    } = row;
    let name = dir_label(&path);
    let toggle_entity = entity.clone();
    let toggle_path = path.clone();
    let remove_path = path.clone();
    h_flex()
        .id(SharedString::from(format!("skill-dir-row-{index}")))
        .w_full()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .hover(|row| row.bg(card))
        .child(Icon::new(IconName::Folder).size(px(16.)).text_color(muted))
        .child(
            v_flex()
                .flex_1()
                .overflow_hidden()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(if enabled { fg } else { muted })
                        .child(name.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("已发现 {count} 个技能")),
                ),
        )
        .child(
            Switch::new(SharedString::from(format!("skill-dir-{index}")))
                .small()
                .checked(enabled)
                .color(accent)
                .accessibility_label(SharedString::from(format!("启用目录 {name}")))
                .on_click(move |checked, _, cx| {
                    let enabled = *checked;
                    let path = toggle_path.clone();
                    toggle_entity
                        .update(cx, |this, cx| this.set_skill_dir_enabled(path, enabled, cx))
                        .ok();
                }),
        )
        .child(
            Button::new(SharedString::from(format!("skill-dir-del-{index}")))
                .ghost()
                .xsmall()
                .icon(IconName::Delete)
                .tooltip(SharedString::from(format!("移除 {path}")))
                .accessibility_label("移除技能目录")
                .on_click(move |_, _, cx| {
                    let path = remove_path.clone();
                    entity
                        .update(cx, |this, cx| this.remove_skill_dir(path, cx))
                        .ok();
                }),
        )
}

pub(super) struct SkillEntryRow {
    pub(super) index: usize,
    pub(super) name: String,
    pub(super) path: String,
    pub(super) summary: String,
    pub(super) enabled: bool,
    pub(super) switch_disabled: bool,
    pub(super) entity: WeakEntity<SettingsPane>,
    pub(super) border: Hsla,
    pub(super) card: Hsla,
    pub(super) fg: Hsla,
    pub(super) muted: Hsla,
    pub(super) accent: Hsla,
    pub(super) radius: Pixels,
}

pub(super) fn skill_entry_row(row: SkillEntryRow) -> impl IntoElement {
    let SkillEntryRow {
        index,
        name,
        path,
        summary,
        enabled,
        switch_disabled,
        entity,
        border,
        card,
        fg,
        muted,
        accent,
        radius,
    } = row;
    let summary = if summary.is_empty() {
        "无短描述".to_string()
    } else {
        summary
    };
    let label = name.clone();
    h_flex()
        .id(SharedString::from(format!("skill-row-{index}")))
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
            Icon::new(IconName::FileText)
                .size(px(16.))
                .text_color(muted),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .child(div().text_sm().font_semibold().text_color(fg).child(name))
                .child(
                    div()
                        .w_full()
                        .overflow_x_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_xs()
                        .text_color(muted)
                        .child(summary),
                ),
        )
        .child(
            Switch::new(SharedString::from(format!("skill-on-{index}")))
                .small()
                .checked(enabled)
                .disabled(switch_disabled)
                .color(accent)
                .accessibility_label(SharedString::from(format!("启用技能 {label}")))
                .on_click(move |checked, _, cx| {
                    let enabled = *checked;
                    entity
                        .update(cx, |this, cx| {
                            this.set_skill_enabled(path.clone(), enabled, cx)
                        })
                        .ok();
                }),
        )
}

pub(super) fn dir_label(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_string()
}
