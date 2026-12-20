//! 模型弹窗的字段、芯片与推理档位。

use super::*;

pub(super) fn smart_row(
    smart: bool,
    success: Hsla,
    muted: Hsla,
    entity: WeakEntity<ModelDraft>,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .items_center()
                .gap_1()
                .child(div().text_sm().text_color(muted).child("智能配置"))
                .child(help_button(
                    "model-help-smart",
                    "根据模型 ID、Base URL 和 API 格式匹配推荐配置。手动改过的项不再跟随推荐。",
                )),
        )
        .child(
            Switch::new("model-smart")
                .small()
                .checked(smart)
                .color(success)
                .on_change(move |checked, _, cx| {
                    let enabled = *checked;
                    entity
                        .update(cx, |draft, cx| {
                            draft.smart = enabled;
                            cx.notify();
                        })
                        .ok();
                }),
        )
}

pub(super) fn advanced_toggle(open: bool, entity: WeakEntity<ModelDraft>) -> impl IntoElement {
    let icon = if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    Button::new("model-advanced")
        .ghost()
        .small()
        .icon(icon)
        .label("高级配置")
        .on_click(move |_, _, cx| {
            entity
                .update(cx, |draft, cx| {
                    draft.advanced = !draft.advanced;
                    cx.notify();
                })
                .ok();
        })
}

pub(super) fn field(
    label: &'static str,
    help: Option<&'static str>,
    muted: impl Into<Hsla>,
    control: impl IntoElement,
) -> impl IntoElement {
    let muted = muted.into();
    v_flex()
        .w_full()
        .gap_1()
        .child(
            h_flex()
                .items_center()
                .gap_1()
                .child(div().text_sm().text_color(muted).child(label))
                .when_some(help, |row, help| {
                    row.child(help_button(format!("model-help-{label}"), help))
                }),
        )
        .child(control)
}

pub(super) fn help_button(id: impl Into<SharedString>, tip: &'static str) -> impl IntoElement {
    Button::new(id.into())
        .ghost()
        .xsmall()
        .icon(gpui_kit::assets::IconName::Info)
        .tooltip(tip)
}

pub(super) fn modality_chip(
    label: &'static str,
    selected: bool,
    locked: bool,
    colors: ChipColors,
    entity: WeakEntity<ModelDraft>,
    toggle: impl Fn(&mut ModelDraft) + 'static,
) -> impl IntoElement {
    let ChipColors {
        border,
        primary,
        on_primary,
        secondary,
    } = colors;
    let id = SharedString::from(format!("model-chip-{label}"));
    h_flex()
        .id(id)
        .items_center()
        .gap_2()
        .px_3()
        .h(px(34.))
        .rounded_md()
        .border_1()
        .border_color(border)
        .when(selected, |chip| chip.bg(secondary))
        .cursor_pointer()
        .child(check_box(selected, primary, on_primary, border))
        .child(div().text_sm().child(label))
        .on_click(move |_, _, cx| {
            if locked {
                return;
            }
            entity
                .update(cx, |draft, cx| {
                    toggle(draft);
                    cx.notify();
                })
                .ok();
        })
}

pub(super) fn check_box(
    selected: bool,
    primary: Hsla,
    on_primary: Hsla,
    border: Hsla,
) -> impl IntoElement {
    div()
        .size(px(14.))
        .flex_shrink_0()
        .rounded_sm()
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |box_| {
            box_.bg(primary)
                .border_color(primary)
                .text_color(on_primary)
                .child(Icon::new(gpui_kit::assets::IconName::Check).size(px(10.)))
        })
        .when(!selected, |box_| box_.border_color(border))
}

pub(super) fn reasoning_levels(
    draft: &ModelDraft,
    border: Hsla,
    entity: WeakEntity<ModelDraft>,
) -> impl IntoElement {
    let composing = draft.composing;
    h_flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .children(
            draft
                .levels
                .iter()
                .cloned()
                .enumerate()
                .map(|(index, level)| {
                    let entity = entity.clone();
                    let remove_label = level.clone();
                    h_flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .h(px(32.))
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .child(div().text_sm().child(level))
                        .child(
                            Button::new(SharedString::from(format!("model-level-remove-{index}")))
                                .ghost()
                                .xsmall()
                                .icon(gpui_kit::assets::IconName::X)
                                .tooltip(format!("删除推理等级：{remove_label}"))
                                .on_click(move |_, _, cx| {
                                    entity
                                        .update(cx, |draft, cx| {
                                            if index < draft.levels.len() {
                                                draft.levels.remove(index);
                                            }
                                            cx.notify();
                                        })
                                        .ok();
                                }),
                        )
                }),
        )
        .when(composing, |row| {
            row.child(Input::new(&draft.level).w(px(120.)))
        })
        .child({
            let entity = entity.clone();
            Button::new("model-level-add")
                .outline()
                .small()
                .icon(IconName::Plus)
                .tooltip("添加推理等级")
                .on_click(move |_, window, cx| {
                    entity
                        .update(cx, |draft, cx| {
                            if draft.composing && !draft.commit_level(cx) {
                                return;
                            }
                            draft.composing = true;
                            draft
                                .level
                                .update(cx, |input, cx| input.set_value("", window, cx));
                            draft.level.update(cx, |input, cx| input.focus(window, cx));
                            cx.notify();
                        })
                        .ok();
                })
        })
}

pub(super) fn flag(caps: &Value, pointer: &str) -> bool {
    caps.pointer(pointer)
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub(super) fn positive_u32(raw: &str) -> Option<u32> {
    let parsed: u64 = raw.trim().parse().ok()?;
    if parsed == 0 || parsed > u32::MAX as u64 {
        None
    } else {
        Some(parsed as u32)
    }
}
