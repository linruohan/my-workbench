//! 通知设置页。

use super::{SettingsPane, poke};
use crate::state::AppState;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::*;

pub(super) fn notify_page(state: AppState, entity: WeakEntity<SettingsPane>) -> SettingPage {
    let read = state.clone();
    SettingPage::new("通知")
        .icon(Icon::new(IconName::Bell))
        .resettable(false)
        .group(
            SettingGroup::new().title("提醒").item(
                SettingItem::new(
                    "系统桌面通知",
                    SettingField::switch(
                        move |_| read.with(|s| s.prefs.system_notifications),
                        move |enabled, cx: &mut App| {
                            state.with_mut(|s| s.prefs.system_notifications = enabled);
                            state.persist_prefs();
                            if enabled {
                                let _ = wb_host::show_system_notification(
                                    "my-workbench",
                                    "系统通知已开启",
                                );
                            }
                            poke(&entity, cx);
                        },
                    ),
                )
                .description("任务提醒和定时投递会尝试弹出系统 Toast。"),
            ),
        )
        .group(
            SettingGroup::new().title("边界").item(
                SettingItem::new(
                    "提醒只在应用运行时触发",
                    SettingField::render(|_, _, _| {
                        div()
                            .text_sm()
                            .child("到点提醒每 15 秒检查一次：窗口收到托盘还在跑，完全退出后到点的那一次不会补发；\
关机 / 休眠期间也不会提醒，重启后逾期的提醒会一次性出现在通知面板。")
                    }),
                )
                .description("提醒精度与关机行为的产品边界。"),
            ),
        )
}
