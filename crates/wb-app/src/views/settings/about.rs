//! 关于页。

use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::*;

pub(super) fn about_page() -> SettingPage {
    SettingPage::new("关于")
        .icon(Icon::new(IconName::Info))
        .resettable(false)
        .group(SettingGroup::new().item(SettingItem::render(|_, _, cx| {
            v_flex()
                .gap_3()
                .w_full()
                .items_center()
                .justify_center()
                .py_8()
                .child(Icon::new(IconName::GalleryVerticalEnd).size_16())
                .child("个人工作台")
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "版本 {} · 本地优先，数据留在这台电脑上。",
                            env!("CARGO_PKG_VERSION")
                        )),
                )
        })))
}
