//! 模型设置页的标签、状态点与格式文案。

use super::*;

pub(super) fn field_label(text: &'static str, muted: Hsla) -> impl IntoElement {
    div().text_sm().text_color(muted).child(text)
}

pub(super) fn status_dot(color: Hsla) -> impl IntoElement {
    div().size(px(8.)).flex_shrink_0().rounded_full().bg(color)
}

pub(super) fn status_color(provider: &ProviderConfig, has_key: bool, cx: &App) -> Hsla {
    if !provider.enabled {
        return cx.theme().muted_foreground;
    }
    if is_local_provider(provider) {
        return cx.theme().success;
    }
    let missing = provider.base_url.trim().is_empty() || (provider.api_key_required && !has_key);
    if missing {
        cx.theme().warning
    } else {
        cx.theme().success
    }
}

pub(super) fn kind_label(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Builtin => "内置",
        ProviderKind::OpenaiChatCompletions => "Chat Completions (/chat/completions)",
        ProviderKind::OpenaiResponses => "Responses (/responses)",
        ProviderKind::AnthropicMessages => "Anthropic Messages (/messages)",
    }
}
