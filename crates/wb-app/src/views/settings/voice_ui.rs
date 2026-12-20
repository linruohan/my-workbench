//! 语音设置页的分组渲染与引擎文案。

use super::voice_groups::{engine_group, language_group, recording_group};
use super::{SettingsPane, poke};
use crate::state::AppState;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::*;
use wb_host::voice_ptt_set_enabled;

pub(super) use super::voice_engines::active_engine_id;

/// Placeholder device id meaning "follow the system default".
pub(in crate::views::settings) const SPEECH_DEFAULT_DEVICE: &str = "__system_default__";

/// Reload the resident recognizer after a voice preference change.
pub(in crate::views::settings) fn rewarm_voice(state: &AppState) {
    let on = state.with(|s| s.prefs.voice.enabled || s.prefs.voice.caps_lock_ptt);
    if on {
        voice_ptt_set_enabled(true);
    }
}

/// Messages from the background download thread back to the UI.
pub(super) enum WorkerEvent {
    Progress(wb_host::DownloadProgress),
    Finished(anyhow::Result<wb_host::SpeechStatus>),
}

/// Language choices for engines that accept one.
pub(in crate::views::settings) fn speech_language_choices() -> Vec<(SharedString, SharedString)> {
    [
        ("auto", "自动识别"),
        ("zh", "中文"),
        ("en", "英文"),
        ("ja", "日文"),
        ("ko", "韩文"),
        ("yue", "粤语"),
    ]
    .into_iter()
    .map(|(value, label)| (value.into(), label.into()))
    .collect()
}

/// Everything the voice page needs from `SettingsPane`.
pub(super) struct VoiceForm {
    pub(super) statuses: Vec<wb_host::SpeechStatus>,
    pub(super) busy: Option<String>,
    pub(super) progress: Option<wb_host::DownloadProgress>,
    pub(super) devices: Vec<String>,
    pub(super) message: String,
    pub(super) warm: bool,
    /// A background status scan is in flight.
    pub(super) scanning: bool,
}

pub(super) fn voice_page(
    state: AppState,
    entity: WeakEntity<SettingsPane>,
    form: VoiceForm,
) -> SettingPage {
    let VoiceForm {
        statuses,
        busy,
        progress,
        devices,
        message,
        warm,
        scanning,
    } = form;

    // Everything below the switch only exists once voice input is on.
    let enabled = state.with(|s| s.prefs.voice.enabled);
    let read = state.clone();
    let toggle_state = state.clone();
    let toggle_entity = entity.clone();
    let page = SettingPage::new("语音输入")
        .icon(Icon::new(IconName::Mic))
        .resettable(false)
        .group(
            SettingGroup::new()
                .title("语音输入")
                .description(
                    "本地识别，录音不出这台电脑。按住 CapsLock 说话，松手后转写并粘贴到当前输入框。",
                )
                .item(
                    SettingItem::new(
                        "启用语音输入",
                        SettingField::switch(
                            move |_| read.with(|s| s.prefs.voice.enabled),
                            move |enabled, cx: &mut App| {
                                toggle_state.with_mut(|s| {
                                    s.prefs.voice.enabled = enabled;
                                    s.prefs.voice.caps_lock_ptt = enabled;
                                });
                                voice_ptt_set_enabled(enabled);
                                toggle_state.persist_prefs();
                                poke(&toggle_entity, cx);
                            },
                        ),
                    )
                    .description("开启后按住 CapsLock 说话，松手结束；关闭则收起下方全部设置。"),
                ),
        );

    if !enabled {
        return page;
    }

    page.group(engine_group(
        state.clone(),
        entity.clone(),
        statuses,
        busy,
        progress,
        scanning,
    ))
    .group(language_group(state.clone(), entity.clone(), devices))
    .group(recording_group(entity, message, warm))
}
