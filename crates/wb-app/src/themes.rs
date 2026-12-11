//! Appearance: apply a Hadron `ThemePreset` and keep radius / font / scrollbar on top.
//!
//! 单一主题源：主题来自 `wb_hadron::theme_config`（7 个 curated preset），
//! 不再读写 `themes/*.json`，也不再使用 `gpui_kit::ThemeRegistry`。gpui 的
//! `Theme` 只作为渲染载体被 `apply_config` 注入。

use crate::appearance::{apply_theme_pref, apply_ui_font};
use crate::state::AppState;
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::{ActiveTheme as _, Theme};
use gpui_kit::{App, Window};
use std::rc::Rc;
use wb_domain::{AppPrefs, ThemeModePref};
use wb_hadron::theme_config::{PRESET_NAMES, theme_config};

pub fn init(cx: &mut App) {
    apply_saved_appearance(None, cx);
}

/// 可供选择的主题名（7 个 curated Hadron preset）。
pub fn theme_names() -> Vec<&'static str> {
    PRESET_NAMES.to_vec()
}

/// Apply the prefs file: named preset, light/dark, then local overrides.
pub fn apply_saved_appearance(window: Option<&mut Window>, cx: &mut App) {
    let prefs = wb_store::load_prefs().unwrap_or_else(|err| {
        log::warn!("读取外观设置失败: {err}");
        AppPrefs::default()
    });
    let named = prefs
        .theme_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Obsidian");
    if !apply_named_theme(named, cx) {
        log::warn!("未找到主题 {named}，回退 Obsidian");
        apply_named_theme("Obsidian", cx);
    }
    apply_theme_pref(prefs.theme_mode, window, cx);
    apply_overrides_from(&prefs, cx);
}

pub fn select_theme(name: &str, state: &AppState, cx: &mut App) {
    if !apply_named_theme(name, cx) {
        log::warn!("未找到主题: {name}");
        return;
    }
    let mode = if cx.theme().is_dark() {
        ThemeModePref::Dark
    } else {
        ThemeModePref::Light
    };
    state.with_mut(|prefs| {
        prefs.prefs.theme_name = Some(name.to_string());
        prefs.prefs.theme_mode = mode;
    });
    state.persist_prefs();
    reapply_overrides(state, cx);
}

pub fn set_theme_mode(
    mode: ThemeModePref,
    state: &AppState,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    state.with_mut(|prefs| prefs.prefs.theme_mode = mode);
    state.persist_prefs();
    apply_theme_pref(mode, window, cx);
    reapply_overrides(state, cx);
}

pub fn set_font_size(size: f32, state: &AppState, cx: &mut App) {
    state.with_mut(|prefs| prefs.prefs.font_size = Some(size));
    state.persist_prefs();
    Theme::update(cx, |theme| theme.font_size = gpui_kit::px(size));
}

pub fn set_radius(radius: f32, state: &AppState, cx: &mut App) {
    state.with_mut(|prefs| prefs.prefs.ui_radius = Some(radius));
    state.persist_prefs();
    Theme::update(cx, |theme| apply_radius(theme, radius));
}

pub fn set_scrollbar_mode(mode: ScrollbarMode, state: &AppState, cx: &mut App) {
    state.with_mut(|prefs| prefs.prefs.scrollbar_mode = Some(scrollbar_id(mode).to_string()));
    state.persist_prefs();
    Theme::set_scrollbar_mode(mode, cx);
}

/// Put saved radius, font and scrollbar back after a theme or mode switch.
pub fn reapply_overrides(state: &AppState, cx: &mut App) {
    let prefs = state.with(|prefs| prefs.prefs.clone());
    apply_overrides_from(&prefs, cx);
}

fn apply_named_theme(name: &str, cx: &mut App) -> bool {
    let Some(config) = theme_config(name) else {
        return false;
    };
    let config = Rc::new(config);
    Theme::update(cx, |theme| theme.apply_config(&config));
    // 内嵌 chamber 的取色 helper（bg_surface / accent / 语法色等）跟着同一个
    // preset 走；否则它会在工作区切换等时机用 chamber.json 的 preset 重刷
    // 全局 Theme，把这里刚换好的颜色盖回去。
    wb_hadron::theme::sync_embedded_preset(name);
    true
}

fn apply_overrides_from(prefs: &AppPrefs, cx: &mut App) {
    let radius = prefs.ui_radius;
    let font_size = prefs.font_size;
    if radius.is_some() || font_size.is_some() {
        Theme::update(cx, |theme| {
            if let Some(radius) = radius {
                apply_radius(theme, radius);
            }
            if let Some(size) = font_size {
                theme.font_size = gpui_kit::px(size);
            }
        });
    }
    apply_ui_font(prefs.ui_font.clone(), cx);
    if let Some(mode) = prefs.scrollbar_mode.as_deref().and_then(parse_scrollbar) {
        Theme::set_scrollbar_mode(mode, cx);
    }
}

fn apply_radius(theme: &mut Theme, radius: f32) {
    theme.radius = gpui_kit::px(radius);
    theme.radius_lg = if radius > 0. {
        gpui_kit::px(radius + 2.)
    } else {
        gpui_kit::px(0.)
    };
}

fn scrollbar_id(mode: ScrollbarMode) -> &'static str {
    match mode {
        ScrollbarMode::Scrolling => "scrolling",
        ScrollbarMode::Hover => "hover",
        ScrollbarMode::Always => "always",
    }
}

fn parse_scrollbar(raw: &str) -> Option<ScrollbarMode> {
    match raw.trim() {
        "scrolling" => Some(ScrollbarMode::Scrolling),
        "hover" => Some(ScrollbarMode::Hover),
        "always" => Some(ScrollbarMode::Always),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_mode_round_trips() {
        for mode in [
            ScrollbarMode::Scrolling,
            ScrollbarMode::Hover,
            ScrollbarMode::Always,
        ] {
            assert_eq!(parse_scrollbar(scrollbar_id(mode)), Some(mode));
        }
        assert_eq!(parse_scrollbar("nope"), None);
    }
}
