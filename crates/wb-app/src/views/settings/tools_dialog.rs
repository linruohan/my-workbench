//! 本机工具详情弹窗。

use super::tools_meta::status_of;
use super::*;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::prelude::FluentBuilder as _;
use std::path::{Path, PathBuf};
use wb_host::{ToolAvailability, ToolRow};

/// 文件就打开所在目录，目录则打开自身。探测放到后台，避免网络路径卡住点击。
pub(super) fn tool_open_target(path: &Path) -> PathBuf {
    if path.is_file() {
        path.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

impl SettingsPane {
    pub(in crate::views::settings) fn open_tool_location(
        &mut self,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let target = cx
                .background_executor()
                .spawn(async move { tool_open_target(&path) })
                .await;
            this.update(cx, |_, cx| {
                cx.open_with_system(&target);
            })
            .ok();
        })
        .detach();
    }
}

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
    let open_location = location.clone().filter(|path| !path.is_empty());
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
                    let entity = entity.clone();
                    row.child(
                        Button::new("tool-open-location")
                            .small()
                            .label("打开位置")
                            .on_click(move |_, _, cx| {
                                let path = PathBuf::from(&path);
                                entity
                                    .update(cx, |this, cx| this.open_tool_location(path, cx))
                                    .ok();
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

#[cfg(test)]
mod tests {
    use super::tool_open_target;

    #[test]
    fn tool_open_target_uses_parent_for_files() {
        let tmp = std::env::temp_dir().join(format!(
            "wb-tool-open-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("tool.exe");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(tool_open_target(&file), tmp);
        assert_eq!(tool_open_target(&tmp), tmp);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
