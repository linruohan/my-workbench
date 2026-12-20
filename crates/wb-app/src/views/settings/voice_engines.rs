//! 语音引擎卡片、容量文案与当前引擎选择。

use super::*;
use crate::style;
use gpui_kit::prelude::FluentBuilder as _;

/// One card per engine: verified files, byte totals and its actions.
pub(super) fn render_engine_list(
    entity: &WeakEntity<SettingsPane>,
    statuses: &[wb_host::SpeechStatus],
    busy: Option<&str>,
    live: Option<&wb_host::DownloadProgress>,
    scanning: bool,
    active: &str,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let fg = cx.theme().foreground;
    let border = cx.theme().border;
    let success = cx.theme().success;
    let warning = cx.theme().warning;
    let radius = cx.theme().radius;

    v_flex()
        .w_full()
        .gap_2()
        .children(wb_host::speech_engines().into_iter().map(|info| {
            let status = statuses.iter().find(|st| st.engine == info.id);
            let selected = info.id == active;
            let is_busy = busy == Some(info.id.as_str());
            let ready = status.is_some_and(|st| st.ready);
            // While a download runs, show the streamed file instead of the
            // stale on-disk status.
            let live = live.filter(|_| is_busy);
            let (icon, tone, text) = match (live, status) {
                (Some(p), _) => (
                    IconName::LoaderCircle,
                    warning,
                    format!("正在下载 {}（{}%）", p.file, p.percent()),
                ),
                (None, Some(st)) if st.ready => (
                    IconName::CircleCheck,
                    success,
                    if selected {
                        "本地资源已准备，识别引擎保持热备"
                    } else {
                        "本地资源已准备"
                    }
                    .to_string(),
                ),
                // Files are fine but the runtime is missing: downloading again
                // would not help, so say what is actually wrong.
                (None, Some(st)) if st.runtime_missing => (
                    IconName::CircleAlert,
                    warning,
                    st.message
                        .clone()
                        .unwrap_or_else(|| "缺少识别运行时".into()),
                ),
                (None, Some(st)) => (
                    IconName::CircleAlert,
                    warning,
                    st.message.clone().unwrap_or_else(|| "尚未下载".into()),
                ),
                (None, None) => (
                    IconName::CircleAlert,
                    warning,
                    "无法读取模型目录".to_string(),
                ),
            };
            // Before the background scan finishes there is no status yet;
            // saying the directory is unreadable would be wrong.
            let (icon, tone, text) = if status.is_none() && scanning {
                (
                    IconName::LoaderCircle,
                    warning,
                    "正在检查本地模型…".to_string(),
                )
            } else {
                (icon, tone, text)
            };
            let progress = match live {
                Some(p) if p.total > 0 => p.done as f32 / p.total as f32,
                _ => status.map(|st| st.progress()).unwrap_or(0.0),
            };
            let progress = progress.clamp(0.0, 1.0);
            let bytes = match live {
                Some(p) => format_bytes(p.done, p.total.max(p.done)),
                None => status
                    .map(|st| format_bytes(st.present_bytes, st.total_bytes))
                    .unwrap_or_else(|| "—".into()),
            };
            let download = entity.clone();
            let remove = entity.clone();
            let download_id = info.id.clone();
            let remove_id = info.id.clone();
            let can_remove = status.is_some_and(|st| st.present_bytes > 0);

            v_flex()
                .w_full()
                .gap_2()
                .rounded(radius)
                .border_1()
                .border_color(if selected { tone } else { border })
                .p_2()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Icon::new(icon).size(px(16.)).text_color(tone))
                                .child(
                                    v_flex()
                                        .gap_1()
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .text_color(fg)
                                                        .child(info.label.clone()),
                                                )
                                                .when(selected, |row| {
                                                    row.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted)
                                                            .child("当前使用"),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(muted)
                                                .child(info.detail.clone()),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "speech-dl-{}",
                                        info.id
                                    )))
                                    .small()
                                    .when(!ready, |button| button.primary())
                                    .disabled(busy.is_some())
                                    .label(if is_busy {
                                        "下载中"
                                    } else if ready {
                                        "重新下载"
                                    } else {
                                        "下载"
                                    })
                                    .on_click(
                                        move |_, _, cx| {
                                            let download_id = download_id.clone();
                                            download
                                                .update(cx, |this, cx| {
                                                    this.download_speech(download_id, cx)
                                                })
                                                .ok();
                                        },
                                    ),
                                )
                                .when(can_remove && busy.is_none(), |row| {
                                    row.child(
                                        Button::new(SharedString::from(format!(
                                            "speech-rm-{}",
                                            info.id
                                        )))
                                        .small()
                                        .ghost()
                                        .label("删除")
                                        .on_click(
                                            move |_, _, cx| {
                                                let remove_id = remove_id.clone();
                                                remove
                                                    .update(cx, |this, cx| {
                                                        this.remove_speech(remove_id, cx)
                                                    })
                                                    .ok();
                                            },
                                        ),
                                    )
                                }),
                        ),
                )
                .child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .gap_2()
                                .child(div().text_xs().text_color(tone).child(text))
                                .child(div().text_xs().text_color(muted).child(bytes)),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(3.))
                                .rounded_full()
                                .bg(style::raised(cx))
                                .child(
                                    div().h_full().rounded_full().w(relative(progress)).bg(tone),
                                ),
                        )
                        .child(div().text_xs().text_color(muted).child(format!(
                            "{} · 约 {} MB",
                            info.languages,
                            info.total_bytes / 1_000_000
                        ))),
                )
                .into_any_element()
        }))
        .into_any_element()
}

pub(super) fn format_bytes(present: u64, total: u64) -> String {
    let mb = |bytes: u64| bytes as f64 / 1_048_576.0;
    if total == 0 {
        return "—".into();
    }
    format!("{:.0} / {:.0} MB", mb(present), mb(total))
}

/// Stored engine id, falling back to SenseVoice.
pub(super) fn active_engine_id(engine: &Option<String>) -> String {
    engine
        .as_deref()
        .map(wb_host::normalize_engine)
        .unwrap_or_else(|| wb_host::ENGINE_SENSEVOICE.into())
}

/// The engine to act on: the stored choice, else the first one that is ready.
pub(super) fn active_engine(state: &AppState, statuses: &[wb_host::SpeechStatus]) -> String {
    let stored = state.with(|s| active_engine_id(&s.prefs.voice.engine));
    if statuses.iter().any(|st| st.engine == stored) {
        return stored;
    }
    statuses
        .iter()
        .find(|st| st.ready)
        .map(|st| st.engine.clone())
        .unwrap_or(stored)
}
