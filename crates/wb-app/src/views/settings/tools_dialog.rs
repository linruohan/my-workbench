//! 本机工具详情弹窗。

use super::tools_meta::status_of;
use super::*;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::prelude::FluentBuilder as _;
use std::path::{Path, PathBuf};
use wb_host::{ToolAvailability, ToolRow};

pub(super) fn tool_dialog(
    dialog: Dialog,
    row: Option<ToolRow>,
    busy: bool,
    entity: WeakEntity<SettingsPane>,
) -> Dialog {
    let Some(row) = row else {
        return dialog.title("工具");
    };
    let (status, _) = status_of(&row);
    let name = row.name;
    let id = row.id;
    let fetchable = row.fetchable && row.availability != ToolAvailability::Installed;
    let location = row.location.clone();
    let open_location = location.clone().filter(|path| PathBuf::from(path).exists());
    dialog
        .title(name)
        .child(
            v_flex()
                .w_full()
                .gap_2()
                .px_4()
                .child(div().text_sm().child(row.description))
                .child(detail_line("状态", status))
                .child(detail_line(
                    "版本",
                    row.version.unwrap_or_else(|| "—".into()),
                ))
                .child(detail_line("位置", location.unwrap_or_else(|| "—".into())))
                .child(detail_line("获取", row.lane_label))
                .child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .pt_2()
                        .child(div().text_sm().font_semibold().child("安装介绍"))
                        .child(div().text_sm().child(row.install_guide)),
                )
                .when_some(row.message, |col, message| {
                    col.child(div().text_sm().child(message))
                }),
        )
        .footer(
            h_flex()
                .w_full()
                .justify_end()
                .gap_2()
                .px_4()
                .pb_2()
                .when_some(open_location, |row, path| {
                    row.child(
                        Button::new("tool-open-location")
                            .small()
                            .label("打开位置")
                            .on_click(move |_, _, cx| {
                                let path = PathBuf::from(&path);
                                let target = if path.is_file() {
                                    path.parent().map(Path::to_path_buf).unwrap_or(path)
                                } else {
                                    path
                                };
                                cx.open_with_system(&target);
                            }),
                    )
                })
                .when(fetchable, |row| {
                    let entity = entity.clone();
                    row.child(
                        Button::new("tool-fetch")
                            .small()
                            .primary()
                            .disabled(busy)
                            .label("获取")
                            .on_click(move |_, window, cx| {
                                entity.update(cx, |this, cx| this.fetch_tool(id, cx)).ok();
                                window.close_dialog(cx);
                            }),
                    )
                })
                .child(
                    Button::new("tool-detail-close")
                        .small()
                        .label("关闭")
                        .on_click(|_, window, cx| {
                            window.close_dialog(cx);
                        }),
                ),
        )
}

pub(super) fn detail_line(label: &'static str, value: impl Into<SharedString>) -> impl IntoElement {
    let value = value.into();
    h_flex()
        .w_full()
        .gap_3()
        .items_start()
        .child(div().min_w(px(56.)).flex_none().text_sm().child(label))
        .child(div().flex_1().text_sm().child(value))
}
