//! 知识库预览：Markdown 样式、`[[链接]]`、图片与标题定位。

use super::*;

mod images;
mod markdown;
mod wiki;

pub(in crate::views::knowledge) use images::*;
pub(in crate::views::knowledge) use markdown::*;
pub(in crate::views::knowledge) use wiki::*;

pub(super) fn kb_surface(
    cx: &Context<KnowledgePane>,
    title: &str,
    body: impl IntoElement,
) -> impl IntoElement {
    let border = style::hairline(cx);
    let radius = style::panel_radius(cx);
    let muted = cx.theme().muted_foreground;
    let secondary = style::card(cx);
    v_flex()
        .size_full()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .overflow_hidden()
        .child(
            h_flex()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .bg(secondary)
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(muted)
                        .child(title.to_string()),
                ),
        )
        .child(div().flex_1().overflow_hidden().child(body))
}

pub(super) fn doc_stats(text: &str) -> (usize, usize) {
    let lines = text.lines().count().max(1);
    let chars = text.chars().count();
    (lines, chars)
}

/// Preview 取色：全部从当前 `Theme` 派生，不自带固定色板。
pub(super) struct KbPreviewPalette {
    primary: Hsla,
    internal_link: Hsla,
    bold: Hsla,
    italic: Hsla,
    code_bg: Hsla,
    code_border: Hsla,
    hr: Hsla,
    selection: Hsla,
    table_head: Hsla,
    table_border: Hsla,
}

pub(super) fn kb_preview_palette(theme: &Theme) -> KbPreviewPalette {
    KbPreviewPalette {
        primary: theme.primary,
        // 链接用 `link` 语义色（preset 点缀色，对比度足够）。不能用 `accent`：
        // 那是「悬停背景」表面色（bg_surface_raised），拿来做文字色几乎看不见。
        internal_link: theme.link,
        bold: theme.foreground,
        italic: theme.foreground,
        code_bg: theme.secondary,
        code_border: theme.border,
        hr: theme.border,
        selection: theme.selection,
        table_head: theme.secondary,
        table_border: theme.border,
    }
}

/// 六级标题的彩虹条颜色：从当前主题的基色取（preset 桥接把它们接到
/// 各 preset 的点缀色上），不再硬编码 Obsidian snippet 的固定 HSL。
pub(super) fn kb_heading_accents(theme: &Theme) -> [Hsla; 6] {
    [
        theme.primary,
        theme.magenta,
        theme.yellow,
        theme.green,
        theme.cyan,
        theme.blue,
    ]
}

pub(super) fn kb_heading_accent(level: u8, accents: &[Hsla; 6]) -> Hsla {
    accents[(level as usize).clamp(1, 6) - 1]
}

pub(super) fn kb_heading_style(level: u8, base: Pixels, accents: &[Hsla; 6]) -> StyleRefinement {
    let accent = kb_heading_accent(level, accents);
    let size = kb_heading_size(level, base);
    let weight = match level {
        1 | 2 => FontWeight::EXTRA_BOLD,
        3 => FontWeight::BOLD,
        _ => FontWeight::SEMIBOLD,
    };
    let pad_y = match level {
        1 => px(8.),
        2 => px(6.),
        3 => px(4.),
        _ => px(2.),
    };
    StyleRefinement::default()
        .text_size(size)
        .font_weight(weight)
        .text_color(accent)
        .border_l(px(4.))
        .border_color(accent)
        .pl_3()
        .py(pad_y)
        .rounded_l(px(10.))
        .bg(accent.opacity(0.16))
}

pub(super) fn kb_heading_size(level: u8, base: Pixels) -> Pixels {
    let scale = match level {
        1 => 2.0,
        2 => 1.6,
        3 => 1.3,
        4 => 1.12,
        5 => 1.0,
        _ => 0.88,
    };
    base * scale
}

pub(super) fn kb_preview_style(theme: &Theme, zoom: f32) -> TextViewStyle {
    let palette = kb_preview_palette(theme);
    let accents = kb_heading_accents(theme);
    let mut code = StyleRefinement::default()
        .p_3()
        .rounded(px(8.))
        .border_1()
        .border_color(palette.code_border)
        .bg(palette.code_bg)
        .font_family(theme.mono_font_family.clone())
        .max_h(px(360.));
    code.overflow.y = Some(Overflow::Scroll);
    let heading_base = theme.font_size * zoom;
    let mut style = TextViewStyle::default()
        .paragraph_gap(rems(0.85))
        .heading_font_size(kb_heading_size)
        .heading(move |level| kb_heading_style(level, heading_base, &accents))
        .link(palette.internal_link)
        .unresolved_link(theme.danger)
        .list(
            StyleRefinement::default()
                .text_color(palette.internal_link)
                .font_weight(FontWeight::BOLD),
        )
        .blockquote(
            StyleRefinement::default()
                .border_l(px(3.))
                .border_color(palette.primary)
                .pl_3()
                .py_1()
                .rounded_r(px(6.))
                .bg(palette.primary.opacity(0.08))
                .text_color(palette.italic),
        )
        .code_block(code)
        .code_background(palette.code_bg)
        .inline_code(HighlightStyle {
            color: Some(palette.bold),
            background_color: Some(palette.code_bg),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        })
        .inline_code_box(
            StyleRefinement::default()
                .px_1()
                .py(px(1.))
                .rounded(px(4.))
                .border_1()
                .border_color(palette.code_border)
                .bg(palette.code_bg)
                .text_color(palette.bold)
                .font_family(theme.mono_font_family.clone()),
        )
        .table(
            StyleRefinement::default()
                .rounded(px(8.))
                .border_1()
                .border_color(palette.table_border),
        )
        .table_head(
            StyleRefinement::default()
                .bg(palette.table_head)
                .text_color(palette.internal_link)
                .font_weight(FontWeight::SEMIBOLD)
                .px_3()
                .py_2(),
        )
        .table_cell(StyleRefinement::default().px_3().py_2())
        .table_row_hover(palette.internal_link.opacity(0.12))
        .border(palette.hr)
        .selection(palette.selection);
    style.heading_base_font_size = theme.font_size * zoom;
    style.highlight_theme = theme.highlight_theme.clone();
    style.is_dark = theme.is_dark();
    style
}

/// callout 颜色在渲染时从当前主题解析（`pick` 是静态取色函数，
/// 这样缓存在 `OnceLock` 里的扩展插件也能跟随主题切换）。
pub(super) fn kb_callout(
    label: &'static str,
    icon: IconName,
    pick: fn(&Theme) -> Hsla,
) -> impl Fn(&mut Window, &mut App) -> Div + Send + Sync + 'static {
    move |_, cx| {
        let color = pick(cx.theme());
        v_flex()
            .p_3()
            .gap_2()
            .rounded(px(8.))
            .border_1()
            .border_color(color.opacity(0.45))
            .bg(color.opacity(0.1))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_color(color)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Icon::new(icon.clone()).text_color(color))
                    .child(label),
            )
    }
}

pub(super) fn kb_markdown_extensions() -> MarkdownExtensions {
    static EXTENSIONS: std::sync::OnceLock<MarkdownExtensions> = std::sync::OnceLock::new();
    EXTENSIONS
        .get_or_init(|| {
            // callout 用语义色，渲染时才从当前主题解析，随 preset 走。
            MarkdownExtensions::default()
                .frontmatter()
                .plugin(FrontmatterPlugin::new())
                .block_surface("note", kb_callout("笔记", IconName::Info, |t| t.info))
                .block_surface("info", kb_callout("信息", IconName::Info, |t| t.info))
                .block_surface("abstract", kb_callout("摘要", IconName::Info, |t| t.info))
                .block_surface("summary", kb_callout("摘要", IconName::Info, |t| t.info))
                .block_surface("tldr", kb_callout("要点", IconName::Info, |t| t.info))
                .block_surface("faq", kb_callout("FAQ", IconName::Info, |t| t.info))
                .block_surface(
                    "tip",
                    kb_callout("提示", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "hint",
                    kb_callout("提示", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "todo",
                    kb_callout("待办", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "success",
                    kb_callout("成功", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "warning",
                    kb_callout("警告", IconName::TriangleAlert, |t| t.warning),
                )
                .block_surface(
                    "important",
                    kb_callout("重要", IconName::Star, |t| t.primary),
                )
                .block_surface("example", kb_callout("示例", IconName::Star, |t| t.primary))
                .block_surface(
                    "caution",
                    kb_callout("注意", IconName::CircleX, |t| t.danger),
                )
                .block_surface(
                    "danger",
                    kb_callout("危险", IconName::CircleX, |t| t.danger),
                )
                .block_surface("bug", kb_callout("缺陷", IconName::CircleX, |t| t.danger))
                .block_surface("error", kb_callout("错误", IconName::CircleX, |t| t.danger))
                .block_surface(
                    "failure",
                    kb_callout("失败", IconName::CircleX, |t| t.danger),
                )
                .block_surface(
                    "quote",
                    kb_callout("引用", IconName::Info, |t| t.foreground),
                )
        })
        .clone()
}
