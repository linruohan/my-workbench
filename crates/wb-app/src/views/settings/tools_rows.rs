//! 本机工具列表行。

use super::tools_dialog::tool_dialog;
use super::tools_meta::{status_of, tool_icon};
use super::*;
use crate::style;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use wb_host::ToolRow;

#[derive(Clone, Copy)]
pub(super) struct ToolRowPalette {
    border: Hsla,
    fg: Hsla,
    muted: Hsla,
    accent: Hsla,
    hover: Hsla,
    radius: Pixels,
}

pub(super) fn render_group(
    title: &str,
    rows: &[ToolRow],
    entity: WeakEntity<SettingsPane>,
    cx: &App,
) -> AnyElement {
    let palette = ToolRowPalette {
        border: style::hairline(cx),
        fg: cx.theme().foreground,
        muted: cx.theme().muted_foreground,
        accent: cx.theme().success,
        hover: cx.theme().accent.opacity(0.35),
        radius: cx.theme().radius,
    };
    v_flex()
        .w_full()
        .gap_2()
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(palette.fg)
                .child(title.to_string()),
        )
        .child(
            v_flex()
                .w_full()
                .children(rows.iter().enumerate().map(|(index, row)| {
                    tool_row(
                        row.clone(),
                        index + 1 == rows.len(),
                        entity.clone(),
                        palette,
                    )
                })),
        )
        .into_any_element()
}

pub(super) fn tool_row(
    row: ToolRow,
    last: bool,
    entity: WeakEntity<SettingsPane>,
    palette: ToolRowPalette,
) -> impl IntoElement {
    let ToolRowPalette {
        border,
        fg,
        muted,
        accent,
        hover,
        radius,
    } = palette;
    let id = row.id;
    let (status, installed) = status_of(&row);
    let toggle_entity = entity.clone();
    let detail_entity = entity;
    h_flex()
        .id(SharedString::from(format!("tool-row-{id}")))
        .w_full()
        .items_start()
        .gap_3()
        .px_2()
        .py_2()
        .rounded(radius)
        .hover(move |row| row.bg(hover))
        .when(!last, |row| row.border_b_1().border_color(border))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .gap_1()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(tool_icon(id)).size(px(16.)).text_color(fg))
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child(row.name),
                        ),
                )
                .child(div().text_xs().text_color(muted).child(row.description)),
        )
        .child(
            div()
                .min_w(px(72.))
                .pt(px(2.))
                .text_sm()
                .text_right()
                .text_color(if installed { accent } else { muted })
                .child(status),
        )
        .child(
            div().pt(px(1.)).child(
                Switch::new(SharedString::from(format!("tool-on-{id}")))
                    .small()
                    .checked(row.enabled)
                    .color(accent)
                    .accessibility_label(SharedString::from(format!("启用 {}", row.name)))
                    .on_click(move |checked, _, cx| {
                        let enabled = *checked;
                        toggle_entity
                            .update(cx, |this, cx| this.set_tool_enabled(id, enabled, cx))
                            .ok();
                    }),
            ),
        )
        .child(
            Button::new(SharedString::from(format!("tool-detail-{id}")))
                .outline()
                .xsmall()
                .label("详情")
                .on_click(move |_, window, cx| {
                    let detail_entity = detail_entity.clone();
                    window.open_dialog(cx, move |dialog, _, cx| {
                        let current = detail_entity
                            .upgrade()
                            .and_then(|pane| pane.read(cx).tool_catalog.row(id).cloned());
                        let busy = detail_entity
                            .upgrade()
                            .is_some_and(|pane| pane.read(cx).tools_busy);
                        tool_dialog(dialog, current, busy, detail_entity.clone())
                    });
                }),
        )
}
