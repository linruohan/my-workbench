//! 无工作区、无会话与录音提示。

use super::*;

pub(super) fn recording_chip(bg: Hsla, fg: Hsla) -> impl IntoElement {
    h_flex()
        .items_center()
        .gap_1p5()
        .text_xs()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(bg)
        .text_color(fg)
        .child(div().size(px(6.)).rounded_full().bg(fg))
        .child("正在录音… 松开 CapsLock 结束")
}

fn empty_card(
    cx: &mut Context<WorkbenchApp>,
    title: &'static str,
    body: &'static str,
    action: impl IntoElement,
) -> impl IntoElement {
    v_flex().size_full().items_center().justify_center().child(
        v_flex()
            .w_full()
            .max_w(px(440.))
            .items_center()
            .gap_3()
            .px_6()
            .py_5()
            .rounded(style::panel_radius(cx))
            .border_1()
            .border_color(style::hairline(cx))
            .bg(style::card(cx))
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(body),
            )
            .child(action),
    )
}

pub(super) fn empty_workspace_state(cx: &mut Context<WorkbenchApp>) -> impl IntoElement {
    empty_card(
        cx,
        "还没有工作区",
        "选择一个目录作为工作区，聊天记录会保存在该目录的 .hadron 下。也可以直接选择已有会话目录，自动回到那段对话。",
        Button::new("empty-add-workspace")
            .primary()
            .label("新建工作区")
            .on_click(cx.listener(|this, _, window, cx| {
                // 与左栏「添加工作区」走同一条路径（只弹系统目录选择器）。
                this.handle_workbench_nav("add-workspace", window, cx);
            })),
    )
}

/// 工作区已就绪、但还没打开任何会话时的主区提示。
pub(super) fn no_session_state(cx: &mut Context<WorkbenchApp>) -> impl IntoElement {
    empty_card(
        cx,
        "还没有打开的会话",
        "从左侧选择一个会话，或新建一个开始聊天。多个会话可以同时打开，各聊各的。",
        Button::new("empty-new-session")
            .primary()
            .label("新建会话")
            .on_click(cx.listener(|this, _, window, cx| {
                this.handle_workbench_nav("new-session", window, cx);
            })),
    )
}
