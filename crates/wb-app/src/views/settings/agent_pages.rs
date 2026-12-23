//! Agent 设置页：目录、插件与命令说明。

use super::SettingsPane;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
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
