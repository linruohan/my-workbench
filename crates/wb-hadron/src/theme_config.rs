//! Theme bridge — the **single source of truth** for app colors.
//!
//! 7 curated `ThemePreset`（chamber 色系）是唯一颜色定义。本模块把
//! `ResolvedTheme` 的语义色展开成 `gpui_kit::ThemeConfig` 的 129 个字段，
//! 供 `wb-app` 的窗口与 gpui 控件统一取色。gpui 的 `Theme` 仅作渲染载体，
//! 不再从 `themes/*.json` 读取任何主题。

use crate::config::{ThemeDefinition, ThemePreset};
use crate::theme::ResolvedTheme;
use gpui_kit::component::highlighter::HighlightThemeStyle;
use gpui_kit::component::{ThemeConfig, ThemeMode};
use gpui_kit::{Rgba, SharedString};

/// Convert a resolved color to `#rrggbb` / `#rrggbbaa`.
fn hex(c: Rgba) -> SharedString {
    let r = (c.r * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (c.g * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (c.b * 255.0).round().clamp(0.0, 255.0) as u8;
    let a = (c.a * 255.0).round().clamp(0.0, 255.0) as u8;
    if a == 255 {
        format!("#{:02x}{:02x}{:02x}", r, g, b).into()
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a).into()
    }
}

fn with_alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}

fn lighten(c: Rgba, t: f32) -> Rgba {
    Rgba {
        r: c.r + (1.0 - c.r) * t,
        g: c.g + (1.0 - c.g) * t,
        b: c.b + (1.0 - c.b) * t,
        a: c.a,
    }
}

fn darken(c: Rgba, t: f32) -> Rgba {
    Rgba {
        r: c.r * (1.0 - t),
        g: c.g * (1.0 - t),
        b: c.b * (1.0 - t),
        a: c.a,
    }
}

/// The 7 curated presets, in display order.
pub const PRESET_NAMES: [&str; 7] = [
    "Obsidian",
    "Oled",
    "Midnight",
    "Tokyo",
    "Nord",
    "Catppuccin",
    "Gruvbox",
];

fn definition_for(preset: ThemePreset) -> ThemeDefinition {
    match preset {
        ThemePreset::Obsidian => ThemeDefinition::preset_obsidian(),
        ThemePreset::Oled => ThemeDefinition::preset_oled(),
        ThemePreset::Midnight => ThemeDefinition::preset_midnight(),
        ThemePreset::Tokyo => ThemeDefinition::preset_tokyo(),
        ThemePreset::Nord => ThemeDefinition::preset_nord(),
        ThemePreset::Catppuccin => ThemeDefinition::preset_catppuccin(),
        ThemePreset::Gruvbox => ThemeDefinition::preset_gruvbox(),
    }
}

fn short_name(preset: ThemePreset) -> &'static str {
    match preset {
        ThemePreset::Obsidian => "Obsidian",
        ThemePreset::Oled => "Oled",
        ThemePreset::Midnight => "Midnight",
        ThemePreset::Tokyo => "Tokyo",
        ThemePreset::Nord => "Nord",
        ThemePreset::Catppuccin => "Catppuccin",
        ThemePreset::Gruvbox => "Gruvbox",
    }
}

/// Build a `gpui_kit::ThemeConfig` from the named `ThemePreset`.
///
/// Returns `None` for names that are not one of the 7 curated Hadron presets.
pub fn theme_config(name: &str) -> Option<ThemeConfig> {
    let preset = ThemePreset::from_str(name)?;
    let r = ResolvedTheme::from_definition(&definition_for(preset));

    let mut config = ThemeConfig::default();
    config.name = SharedString::from(short_name(preset).to_string());
    config.mode = ThemeMode::Dark;
    config.radius = Some(6);
    config.radius_lg = Some(8);
    config.window_radius = Some(12);
    config.shadow = Some(false);
    config.highlight = Some(highlight_style(&r));

    let c = &mut config.colors;

    // 基础表面
    c.background = Some(hex(r.canvas_base));
    c.foreground = Some(hex(r.text_primary));
    c.border = Some(hex(r.border));
    c.caret = Some(hex(r.primary_accent));
    c.ring = Some(hex(with_alpha(r.primary_accent, 0.6)));
    c.selection = Some(hex(with_alpha(r.primary_accent, 0.30)));
    c.window_border = Some(hex(r.border));

    // accent / muted / primary / secondary
    c.accent = Some(hex(r.bg_surface_raised));
    c.accent_foreground = Some(hex(r.text_primary));
    c.muted = Some(hex(r.bg_surface));
    c.muted_foreground = Some(hex(r.text_secondary));
    c.primary = Some(hex(r.primary_accent));
    c.primary_hover = Some(hex(lighten(r.primary_accent, 0.12)));
    c.primary_active = Some(hex(darken(r.primary_accent, 0.12)));
    c.primary_foreground = Some(hex(r.canvas_base));
    c.secondary = Some(hex(r.bg_base));
    c.secondary_hover = Some(hex(r.bg_surface));
    c.secondary_active = Some(hex(r.bg_surface_raised));
    c.secondary_foreground = Some(hex(r.text_primary));

    // input / popover
    c.input = Some(hex(r.input_bg));
    c.popover = Some(hex(r.bg_base));
    c.popover_foreground = Some(hex(r.text_primary));

    // list
    c.list = Some(hex(r.bg_surface));
    c.list_active = Some(hex(with_alpha(r.primary_accent, 0.18)));
    c.list_active_border = Some(hex(r.primary_accent));
    c.list_hover = Some(hex(r.bg_surface_raised));
    c.list_even = Some(hex(darken(r.bg_surface, 0.05)));
    c.list_head = Some(hex(r.bg_surface_raised));
    c.list_highlight_foreground = Some(hex(lighten(r.primary_accent, 0.28)));

    // table（与 list 同构）
    c.table = Some(hex(r.bg_surface));
    c.table_active = Some(hex(with_alpha(r.primary_accent, 0.18)));
    c.table_active_border = Some(hex(r.primary_accent));
    c.table_hover = Some(hex(r.bg_surface_raised));
    c.table_even = Some(hex(darken(r.bg_surface, 0.05)));
    c.table_head = Some(hex(r.bg_surface_raised));
    c.table_head_foreground = Some(hex(r.text_secondary));
    c.table_foot = Some(hex(r.bg_base));
    c.table_foot_foreground = Some(hex(r.text_secondary));
    c.table_row_border = Some(hex(with_alpha(r.text_primary, 0.08)));

    // sidebar
    c.sidebar = Some(hex(r.bg_base));
    c.sidebar_foreground = Some(hex(r.text_primary));
    c.sidebar_accent = Some(hex(r.bg_surface_raised));
    c.sidebar_accent_foreground = Some(hex(r.text_primary));
    c.sidebar_border = Some(hex(r.border));
    c.sidebar_primary = Some(hex(r.primary_accent));
    c.sidebar_primary_foreground = Some(hex(r.canvas_base));

    // title / status bar
    c.title_bar = Some(hex(r.canvas_base));
    c.title_bar_border = Some(hex(r.border));
    c.status_bar = Some(hex(r.canvas_base));
    c.status_bar_border = Some(hex(r.border));

    // tab
    c.tab = Some("#00000000".into());
    c.tab_foreground = Some(hex(r.text_secondary));
    c.tab_active = Some(hex(r.bg_base));
    c.tab_active_foreground = Some(hex(r.text_primary));
    c.tab_bar = Some(hex(r.canvas_base));
    c.tab_bar_segmented = Some(hex(r.bg_surface));

    // scrollbar
    c.scrollbar = Some("#00000000".into());
    c.scrollbar_thumb = Some(hex(with_alpha(r.text_muted, 0.25)));
    c.scrollbar_thumb_hover = Some(hex(with_alpha(r.text_muted, 0.40)));

    // misc surfaces
    c.skeleton = Some(hex(r.bg_surface));
    c.switch = Some(hex(r.bg_surface_raised));
    c.switch_thumb = Some(hex(r.text_primary));
    c.slider_bar = Some(hex(r.primary_accent));
    c.slider_thumb = Some(hex(r.text_primary));
    c.progress_bar = Some(hex(r.primary_accent));
    c.group_box = Some(hex(r.bg_base));
    c.group_box_foreground = Some(hex(r.text_primary));
    c.group_box_title_foreground = Some(hex(r.text_secondary));
    c.overlay = Some(hex(with_alpha(r.canvas_base, 0.5)));

    // status
    c.danger = Some(hex(r.status_error));
    c.danger_hover = Some(hex(lighten(r.status_error, 0.10)));
    c.danger_active = Some(hex(darken(r.status_error, 0.10)));
    c.danger_foreground = Some(hex(r.canvas_base));
    c.info = Some(hex(r.status_info));
    c.info_hover = Some(hex(lighten(r.status_info, 0.10)));
    c.info_active = Some(hex(darken(r.status_info, 0.10)));
    c.info_foreground = Some(hex(r.canvas_base));
    c.success = Some(hex(r.status_success));
    c.success_hover = Some(hex(lighten(r.status_success, 0.10)));
    c.success_active = Some(hex(darken(r.status_success, 0.10)));
    c.success_foreground = Some(hex(r.canvas_base));
    c.warning = Some(hex(r.status_warning));
    c.warning_hover = Some(hex(lighten(r.status_warning, 0.10)));
    c.warning_active = Some(hex(darken(r.status_warning, 0.10)));
    c.warning_foreground = Some(hex(r.canvas_base));

    // link
    c.link = Some(hex(r.link));
    c.link_hover = Some(hex(lighten(r.link, 0.10)));
    c.link_active = Some(hex(darken(r.link, 0.10)));

    // drag / drop
    c.drag_border = Some(hex(r.primary_accent));
    c.drop_target = Some(hex(with_alpha(r.primary_accent, 0.20)));

    // buttons（secondary 为默认外观）
    c.button = Some(hex(r.bg_base));
    c.button_hover = Some(hex(r.bg_surface));
    c.button_active = Some(hex(r.bg_surface_raised));
    c.button_foreground = Some(hex(r.text_primary));
    c.button_secondary = Some(hex(r.bg_base));
    c.button_secondary_hover = Some(hex(r.bg_surface));
    c.button_secondary_active = Some(hex(r.bg_surface_raised));
    c.button_secondary_foreground = Some(hex(r.text_primary));
    c.button_primary = Some(hex(r.primary_accent));
    c.button_primary_hover = Some(hex(lighten(r.primary_accent, 0.12)));
    c.button_primary_active = Some(hex(darken(r.primary_accent, 0.12)));
    c.button_primary_foreground = Some(hex(r.canvas_base));
    c.button_danger = Some(hex(r.status_error));
    c.button_danger_hover = Some(hex(lighten(r.status_error, 0.10)));
    c.button_danger_active = Some(hex(darken(r.status_error, 0.10)));
    c.button_danger_foreground = Some(hex(r.canvas_base));
    c.button_info = Some(hex(r.status_info));
    c.button_info_hover = Some(hex(lighten(r.status_info, 0.10)));
    c.button_info_active = Some(hex(darken(r.status_info, 0.10)));
    c.button_info_foreground = Some(hex(r.canvas_base));
    c.button_success = Some(hex(r.status_success));
    c.button_success_hover = Some(hex(lighten(r.status_success, 0.10)));
    c.button_success_active = Some(hex(darken(r.status_success, 0.10)));
    c.button_success_foreground = Some(hex(r.canvas_base));
    c.button_warning = Some(hex(r.status_warning));
    c.button_warning_hover = Some(hex(lighten(r.status_warning, 0.10)));
    c.button_warning_active = Some(hex(darken(r.status_warning, 0.10)));
    c.button_warning_foreground = Some(hex(r.canvas_base));

    // charts
    c.chart_1 = Some(hex(r.status_info));
    c.chart_2 = Some(hex(r.status_success));
    c.chart_3 = Some(hex(r.status_warning));
    c.chart_4 = Some(hex(r.status_error));
    c.chart_5 = Some(hex(r.primary_accent));
    c.chart_bullish = Some(hex(r.status_success));
    c.chart_bearish = Some(hex(r.status_error));
    c.chart_grid = Some(hex(with_alpha(r.border, 0.30)));

    // accordion / description list
    c.accordion = Some(hex(r.bg_base));
    c.description_list_label = Some(hex(r.bg_surface));
    c.description_list_label_foreground = Some(hex(r.text_secondary));

    // base 色走 serde 注入（字段私有），预览标题彩虹色 / callout 从这些取。
    let config = inject_base_colors(config, &r);

    Some(config)
}

/// `ThemeConfigColors` 的 base 色字段是私有的，只能通过 serde 的 `"base.*"` 键
/// 写入：序列化后注入再反序列化回来。基色接到 preset 的点缀色上，
/// 知识库预览的标题彩虹色与 callout 都从这里取。
fn inject_base_colors(mut config: ThemeConfig, r: &ResolvedTheme) -> ThemeConfig {
    let Ok(mut value) = serde_json::to_value(&config) else {
        return config;
    };
    let Some(colors) = value.get_mut("colors").and_then(|c| c.as_object_mut()) else {
        return config;
    };
    let mut put = |key: &str, color: SharedString| {
        colors.insert(
            key.to_string(),
            serde_json::Value::String(color.to_string()),
        );
    };
    put("base.red", hex(r.status_error));
    put("base.red.light", hex(lighten(r.status_error, 0.15)));
    put("base.green", hex(r.glow_green));
    put("base.green.light", hex(lighten(r.glow_green, 0.15)));
    put("base.yellow", hex(r.glow_amber));
    put("base.yellow.light", hex(lighten(r.glow_amber, 0.15)));
    put("base.blue", hex(r.link));
    put("base.blue.light", hex(lighten(r.link, 0.15)));
    put("base.magenta", hex(r.glow_pink));
    put("base.magenta.light", hex(lighten(r.glow_pink, 0.15)));
    put("base.cyan", hex(r.glow_blue));
    put("base.cyan.light", hex(lighten(r.glow_blue, 0.15)));
    if let Ok(parsed) = serde_json::from_value(value) {
        config = parsed;
    }
    config
}

/// 语法高亮 / 代码编辑器配色，跟 preset 一起展开。
///
/// `gpui_kit` 的 `Theme::default()` 自带的是 **Default Light** 高亮主题
/// （`editor.background = #ffffff`），而 `Theme::apply_config` 只在
/// `ThemeConfig::highlight` 有值时才替换它。所以桥接 preset 时若只写 `colors`，
/// 所有 `Editor`（知识库源码、设置里的 JSON 文本框）都会继续用白底和浅色主题的
/// 语法色：深色界面里源码模式就是一块白板，和右边的渲染预览完全对不上。
///
/// 这里把编辑器底色、行号、状态色与语法色一起按 preset 生成，
/// `Theme::apply_config` 会据此生成配套的 `HighlightTheme`。
fn highlight_style(r: &ResolvedTheme) -> HighlightThemeStyle {
    // 语法色名与 `app/widgets.rs` 的 GitHub Dark 映射对齐，用 preset 的解析色替换。
    // 分两块拼：`json!` 每多一个键都会加深一层宏递归，44 条写在一块会撞上默认的 128 层上限。
    let mut value = serde_json::json!({
        // 与右侧渲染预览同底（页面底色 `bg_base`），源码/分栏两侧不再一块白一块黑。
        "editor.background": hex(r.bg_base),
        "editor.foreground": hex(r.text_primary),
        "editor.active_line.background": hex(with_alpha(r.text_primary, 0.05)),
        "editor.line_number": hex(with_alpha(r.text_secondary, 0.85)),
        "editor.active_line_number": hex(r.text_primary),
        "editor.invisible": hex(with_alpha(r.text_muted, 0.5)),
        "error": hex(r.status_error),
        "warning": hex(r.status_warning),
        "info": hex(r.status_info),
        "success": hex(r.status_success),
        "hint": hex(r.status_info),
        "syntax": {}
    });
    value["syntax"] = serde_json::json!({
        "attribute": { "color": hex(r.syntax_attribute) },
        "boolean": { "color": hex(r.syntax_boolean) },
        "comment": { "color": hex(r.syntax_comment) },
        "comment.doc": { "color": hex(r.syntax_comment) },
        "constant": { "color": hex(r.syntax_constant) },
        "constructor": { "color": hex(r.syntax_function) },
        "embedded": { "color": hex(r.text_primary) },
        "emphasis": { "color": hex(r.syntax_variable), "font_style": "italic" },
        "emphasis.strong": { "color": hex(r.syntax_variable), "font_weight": 700 },
        "enum": { "color": hex(r.syntax_type) },
        "function": { "color": hex(r.syntax_function) },
        "hint": { "color": hex(r.syntax_comment) },
        "keyword": { "color": hex(r.syntax_keyword) },
        "label": { "color": hex(r.syntax_function) },
        "link_text": { "color": hex(r.link) },
        "link_uri": { "color": hex(r.syntax_string) },
        "number": { "color": hex(r.syntax_number) },
        "operator": { "color": hex(r.syntax_operator) },
        "predictive": { "color": hex(r.text_muted) },
        "preproc": { "color": hex(r.syntax_keyword) },
        "primary": { "color": hex(r.syntax_punctuation) },
        "property": { "color": hex(r.syntax_type) },
        "punctuation": { "color": hex(r.syntax_punctuation) },
        "punctuation.bracket": { "color": hex(r.syntax_punctuation) },
        "punctuation.delimiter": { "color": hex(r.syntax_delimiter) },
        "punctuation.list_marker": { "color": hex(r.syntax_tag) },
        "punctuation.special": { "color": hex(r.syntax_keyword) },
        "string": { "color": hex(r.syntax_string) },
        "string.escape": { "color": hex(r.syntax_tag), "font_weight": 700 },
        "string.regex": { "color": hex(r.syntax_string) },
        "string.special": { "color": hex(r.syntax_type) },
        "string.special.symbol": { "color": hex(r.syntax_type) },
        "tag": { "color": hex(r.syntax_tag) },
        "text.code.span": { "color": hex(r.syntax_tag) },
        "text.literal": { "color": hex(r.syntax_tag) },
        "title": { "color": hex(r.syntax_type), "font_weight": 700 },
        "type": { "color": hex(r.syntax_type) },
        "variable": { "color": hex(r.syntax_variable) },
        "variable.special": { "color": hex(r.syntax_variable) },
        "variant": { "color": hex(r.syntax_type) }
    });
    serde_json::from_value(value).expect("preset highlight style must deserialize")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 7 个 curated Hadron preset 都应能展开出完整的关键字段。
    #[test]
    fn seven_presets_expand_fields() {
        for name in PRESET_NAMES {
            let config = theme_config(name).unwrap_or_else(|| panic!("{name} 应能桥接"));
            assert!(config.colors.background.is_some(), "{name} 缺 background");
            assert!(config.colors.foreground.is_some(), "{name} 缺 foreground");
            assert!(config.colors.border.is_some(), "{name} 缺 border");
            assert!(config.colors.primary.is_some(), "{name} 缺 primary");
            assert!(config.colors.list.is_some(), "{name} 缺 list");
            assert!(config.colors.table.is_some(), "{name} 缺 table");
            assert!(config.colors.sidebar.is_some(), "{name} 缺 sidebar");
            // 基色也要给：知识库预览的标题彩虹色与 callout 从这些取。
            // 字段私有，从序列化结果验证注入是否生效。
            let value = serde_json::to_value(&config).unwrap();
            let colors = value["colors"].as_object().unwrap();
            for key in [
                "base.red",
                "base.green",
                "base.yellow",
                "base.blue",
                "base.magenta",
                "base.cyan",
            ] {
                assert!(colors.contains_key(key), "{name} 缺 {key}");
            }
            // 六个基色互不相同，标题彩虹条才可分辨。
            let bases: Vec<&str> = [
                "base.red",
                "base.green",
                "base.yellow",
                "base.blue",
                "base.magenta",
                "base.cyan",
            ]
            .iter()
            .map(|&k| colors[k].as_str().unwrap())
            .collect();
            for pair in bases.windows(2) {
                assert_ne!(pair[0], pair[1], "{name} 基色重复: {pair:?}");
            }
            assert!(
                config.colors.button_primary.is_some(),
                "{name} 缺 button_primary"
            );
            assert!(config.colors.link.is_some(), "{name} 缺 link");
            assert!(config.colors.success.is_some(), "{name} 缺 success");
            // 高亮主题必须跟着 preset 走：缺了它 Editor 会回落到 Default Light 的白底。
            let highlight = config
                .highlight
                .as_ref()
                .unwrap_or_else(|| panic!("{name} 缺 highlight"));
            assert!(
                highlight.editor_background.is_some(),
                "{name} 缺 editor.background"
            );
            assert!(
                highlight.syntax.keyword.is_some(),
                "{name} 缺 syntax.keyword"
            );
            assert!(highlight.syntax.string.is_some(), "{name} 缺 syntax.string");
        }
    }

    /// 代码编辑器底色跟着 preset 走，不能再是 Default Light 的白底。
    #[test]
    fn highlight_background_is_dark_per_preset() {
        let obsidian = theme_config("Obsidian").unwrap();
        let style = obsidian.highlight.expect("Obsidian 应带 highlight");
        let expected = crate::config::parse_hex_color("#171717").unwrap();
        assert_eq!(style.editor_background, Some(expected.into()));
        assert_ne!(
            style.editor_background,
            Some(gpui_kit::Hsla::from(gpui_kit::rgb(0xffffff)))
        );

        // 每个 preset 的底色都不一样（OLED 真黑 vs 东京暗蓝），不能写死一家。
        for name in PRESET_NAMES {
            let config = theme_config(name).unwrap();
            let bg = config.highlight.unwrap().editor_background.unwrap();
            assert!(bg.l < 0.4, "{name} 的编辑器底色应是深色（当前 {bg:?}）");
        }
    }

    /// 非 Hadron preset 的名字返回 None。
    #[test]
    fn unknown_name_falls_through() {
        assert!(theme_config("Adventure").is_none());
        assert!(theme_config("not-a-theme").is_none());
    }

    /// hex 带 alpha 的输出格式正确。
    #[test]
    fn hex_formats_alpha() {
        assert_eq!(
            hex(Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0
            })
            .as_ref(),
            "#ffffff"
        );
        assert_eq!(
            hex(Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.5
            })
            .as_ref(),
            "#00000080"
        );
    }
}
