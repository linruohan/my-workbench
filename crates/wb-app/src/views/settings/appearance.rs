//! 外观设置页。

use super::{SettingsPane, poke};
use crate::appearance::apply_ui_font;
use crate::state::AppState;
use crate::themes;
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::*;
use wb_domain::ThemeModePref;

pub(super) fn appearance_page(
    state: AppState,
    entity: WeakEntity<SettingsPane>,
    theme_name: SharedString,
    font_count: usize,
) -> SettingPage {
    let mode_state = state.clone();
    let mode_write = state.clone();
    let mode_entity = entity.clone();
    let font_state = state.clone();
    let font_write = state.clone();
    let font_entity = entity.clone();
    let web_font_state = state.clone();
    let web_font_write = state.clone();
    let web_font_entity = entity.clone();
    let size_state = state.clone();
    let size_entity = entity.clone();
    let radius_state = state.clone();
    let radius_entity = entity.clone();
    let bar_state = state.clone();
    let bar_entity = entity.clone();

    SettingPage::new("外观")
        .icon(Icon::new(IconName::Sun))
        .resettable(false)
        .group(
            SettingGroup::new()
                .title("主题")
                .in_nav(false)
                .item(
                    SettingItem::new(
                        "主题模式",
                        SettingField::dropdown(
                            vec![
                                ("light".into(), "浅色".into()),
                                ("dark".into(), "深色".into()),
                                ("system".into(), "跟随系统".into()),
                            ],
                            move |_| match mode_state.theme_mode() {
                                ThemeModePref::Light => "light".into(),
                                ThemeModePref::Dark => "dark".into(),
                                ThemeModePref::System => "system".into(),
                            },
                            move |value: SharedString, cx: &mut App| {
                                if let Some(mode) = ThemeModePref::parse(value.as_ref()) {
                                    themes::set_theme_mode(mode, &mode_write, None, cx);
                                    poke(&mode_entity, cx);
                                }
                            },
                        ),
                    )
                    .description(format!("当前配色：{theme_name}")),
                )
                .item(
                    SettingItem::new(
                        "界面字体",
                        SettingField::input(
                            {
                                let font_state = font_state.clone();
                                move |_| {
                                    font_state
                                        .with(|s| s.prefs.ui_font.clone().unwrap_or_default())
                                        .into()
                                }
                            },
                            move |value: SharedString, cx: &mut App| {
                                let family = font_write.with_mut(|s| {
                                    s.prefs.ui_font = if value.trim().is_empty() {
                                        None
                                    } else {
                                        Some(value.trim().to_string())
                                    };
                                    s.prefs.ui_font.clone()
                                });
                                font_write.persist_prefs();
                                apply_ui_font(family, cx);
                                poke(&font_entity, cx);
                            },
                        ),
                    )
                    .description(if font_count == 0 {
                        "留空使用系统界面字体。正在扫描系统字体…".to_string()
                    } else {
                        format!("留空使用系统界面字体。已扫描系统字体 {font_count} 个。")
                    }),
                )
                .item(
                    SettingItem::new(
                        "网页字体",
                        SettingField::input(
                            move |_| {
                                web_font_state
                                    .with(|s| s.prefs.web_font.clone().unwrap_or_default())
                                    .into()
                            },
                            move |value: SharedString, cx: &mut App| {
                                web_font_write.with_mut(|s| {
                                    s.prefs.web_font = if value.trim().is_empty() {
                                        None
                                    } else {
                                        Some(value.trim().to_string())
                                    };
                                });
                                web_font_write.persist_prefs();
                                poke(&web_font_entity, cx);
                            },
                        ),
                    )
                    .description("偏好字段保留。当前主聊天没有独立网页会话，留空即可。"),
                ),
        )
        .group(
            SettingGroup::new()
                .title("密度")
                .in_nav(false)
                .item(
                    SettingItem::new(
                        "字号",
                        SettingField::dropdown(
                            vec![
                                ("18".into(), "大".into()),
                                ("16".into(), "标准".into()),
                                ("14".into(), "小".into()),
                            ],
                            |cx: &App| {
                                SharedString::from(
                                    cx.theme().font_size.as_f32().round().to_string(),
                                )
                            },
                            move |value: SharedString, cx: &mut App| {
                                if let Ok(size) = value.parse::<f32>() {
                                    themes::set_font_size(size, &size_state, cx);
                                    poke(&size_entity, cx);
                                }
                            },
                        ),
                    )
                    .description("标题栏齿轮里也可以改。"),
                )
                .item(
                    SettingItem::new(
                        "圆角",
                        SettingField::dropdown(
                            vec![
                                ("8".into(), "8px".into()),
                                ("6".into(), "6px".into()),
                                ("4".into(), "4px".into()),
                                ("0".into(), "0px".into()),
                            ],
                            |cx: &App| {
                                SharedString::from(cx.theme().radius.as_f32().round().to_string())
                            },
                            move |value: SharedString, cx: &mut App| {
                                if let Ok(radius) = value.parse::<f32>() {
                                    themes::set_radius(radius, &radius_state, cx);
                                    poke(&radius_entity, cx);
                                }
                            },
                        ),
                    )
                    .description("卡片和按钮的圆角。"),
                )
                .item(
                    SettingItem::new(
                        "滚动条",
                        SettingField::dropdown(
                            vec![
                                ("scrolling".into(), "滚动时显示".into()),
                                ("hover".into(), "悬停显示".into()),
                                ("always".into(), "始终显示".into()),
                            ],
                            |cx: &App| match cx.theme().scrollbar_mode {
                                ScrollbarMode::Scrolling => "scrolling".into(),
                                ScrollbarMode::Hover => "hover".into(),
                                ScrollbarMode::Always => "always".into(),
                            },
                            move |value: SharedString, cx: &mut App| {
                                let mode = match value.as_ref() {
                                    "hover" => ScrollbarMode::Hover,
                                    "always" => ScrollbarMode::Always,
                                    _ => ScrollbarMode::Scrolling,
                                };
                                themes::set_scrollbar_mode(mode, &bar_state, cx);
                                poke(&bar_entity, cx);
                            },
                        ),
                    )
                    .description("列表滚动条什么时候出现。"),
                ),
        )
}
