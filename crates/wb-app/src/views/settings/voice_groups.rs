//! 语音设置页的引擎、语言与录音分组。

use super::voice_engines::{active_engine, active_engine_id, render_engine_list};
use super::voice_ui::{SPEECH_DEFAULT_DEVICE, rewarm_voice, speech_language_choices};
use super::{SettingsPane, poke};
use crate::state::AppState;
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Engine picker plus the download / verify controls for the chosen engine.
pub(super) fn engine_group(
    state: AppState,
    entity: WeakEntity<SettingsPane>,
    statuses: Vec<wb_host::SpeechStatus>,
    busy: Option<String>,
    progress: Option<wb_host::DownloadProgress>,
    scanning: bool,
) -> SettingGroup {
    let options: Vec<(SharedString, SharedString)> = wb_host::speech_engines()
        .into_iter()
        .map(|info| (info.id.into(), info.label.into()))
        .collect();
    let engine_read = state.clone();
    let engine_write = state.clone();
    let engine_entity = entity.clone();
    let active = active_engine(&state, &statuses);

    SettingGroup::new()
        .title("识别引擎")
        .description("不同引擎的模型文件相互独立；换引擎后需要各自下载一次。")
        .item(
            SettingItem::new(
                "识别引擎",
                SettingField::dropdown(
                    options,
                    move |_| {
                        engine_read
                            .with(|s| active_engine_id(&s.prefs.voice.engine))
                            .into()
                    },
                    move |value: SharedString, cx: &mut App| {
                        let value = value.to_string();
                        engine_write.with_mut(|s| s.prefs.voice.engine = Some(value));
                        engine_write.persist_prefs();
                        rewarm_voice(&engine_write);
                        poke(&engine_entity, cx);
                    },
                ),
            )
            .description("切换后立即生效，按住 CapsLock 时使用所选引擎。"),
        )
        .item(
            SettingItem::render({
                let entity = entity.clone();
                move |_, _, cx| {
                    render_engine_list(
                        &entity,
                        &statuses,
                        busy.as_deref(),
                        progress.as_ref(),
                        scanning,
                        &active,
                        cx,
                    )
                }
            })
            .keywords(["SenseVoice", "QwenCTC", "Qwen3-ASR", "模型", "下载", "校验"]),
        )
}

/// Language picker; only SenseVoice honours it, QwenCTC detects by itself.
pub(super) fn language_group(
    state: AppState,
    entity: WeakEntity<SettingsPane>,
    devices: Vec<String>,
) -> SettingGroup {
    let lang_read = state.clone();
    let lang_write = state.clone();
    let lang_entity = entity.clone();
    let device_read = state.clone();
    let device_write = state.clone();
    let device_entity = entity.clone();
    let probe_entity = entity.clone();

    let mut device_options: Vec<(SharedString, SharedString)> = vec![(
        SPEECH_DEFAULT_DEVICE.into(),
        match devices.first() {
            Some(default) => format!("系统默认（{default}）").into(),
            None => "系统默认".into(),
        },
    )];
    device_options.extend(
        devices
            .iter()
            .map(|name| (name.clone().into(), name.clone().into())),
    );

    SettingGroup::new()
        .title("输入")
        .item(
            SettingItem::new(
                "识别语言",
                SettingField::dropdown(
                    speech_language_choices(),
                    move |_| {
                        lang_read
                            .with(|s| {
                                s.prefs
                                    .voice
                                    .language
                                    .clone()
                                    .unwrap_or_else(|| "auto".into())
                            })
                            .into()
                    },
                    move |value: SharedString, cx: &mut App| {
                        let value = value.to_string();
                        lang_write.with_mut(|s| {
                            s.prefs.voice.language =
                                if value == "auto" { None } else { Some(value) };
                        });
                        lang_write.persist_prefs();
                        rewarm_voice(&lang_write);
                        poke(&lang_entity, cx);
                    },
                ),
            )
            .description("仅 SenseVoice 使用；QwenCTC 自行判断语种。"),
        )
        .item(
            SettingItem::new(
                "输入设备",
                SettingField::dropdown(
                    device_options,
                    move |_| {
                        device_read
                            .with(|s| {
                                s.prefs
                                    .voice
                                    .input_device
                                    .clone()
                                    .unwrap_or_else(|| SPEECH_DEFAULT_DEVICE.into())
                            })
                            .into()
                    },
                    move |value: SharedString, cx: &mut App| {
                        let value = value.to_string();
                        device_write.with_mut(|s| {
                            s.prefs.voice.input_device = if value == SPEECH_DEFAULT_DEVICE {
                                None
                            } else {
                                Some(value)
                            };
                        });
                        device_write.persist_prefs();
                        rewarm_voice(&device_write);
                        poke(&device_entity, cx);
                    },
                ),
            )
            .description("插拔耳机会重新读取设备；列表为空时表示系统没有可用的麦克风。"),
        )
        .item(
            SettingItem::render(move |_, _, cx| {
                let muted = cx.theme().muted_foreground;
                let entity = probe_entity.clone();
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("speech-probe")
                            .small()
                            .label("测试麦克风")
                            .on_click(move |_, _, cx| {
                                entity
                                    .update(cx, |this, cx| this.probe_speech_device(cx))
                                    .ok();
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child("录 2.5 秒并显示峰值音量，可用来确认设备是否可用。"),
                    )
            })
            .keywords(["麦克风", "设备", "音量", "测试"]),
        )
}

/// Recording hint plus the most recent status line.
pub(super) fn recording_group(
    entity: WeakEntity<SettingsPane>,
    message: String,
    warm: bool,
) -> SettingGroup {
    let refresh = entity.clone();
    let prepare = entity.clone();
    let warm_entity = entity.clone();
    SettingGroup::new()
        .title("说话与状态")
        .description("说出来，记下来。")
        .item(
            SettingItem::render(move |_, _, cx| {
                let muted = cx.theme().muted_foreground;
                let success = cx.theme().success;
                let border = style::hairline(cx);
                let fg = cx.theme().foreground;
                let refresh = refresh.clone();
                let prepare = prepare.clone();
                let warm_entity = warm_entity.clone();
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                Button::new("speech-refresh")
                                    .small()
                                    .secondary()
                                    .label("重新检查")
                                    .on_click(move |_, _, cx| {
                                        refresh.update(cx, |this, cx| this.refresh_speech(cx)).ok();
                                    }),
                            )
                            .child(
                                Button::new("speech-prepare")
                                    .small()
                                    .label("准备目录")
                                    .on_click(move |_, _, cx| {
                                        let engine = prepare
                                            .upgrade()
                                            .map(|pane| pane.read(cx).active_speech_engine())
                                            .unwrap_or_else(wb_host::speech_active_engine);
                                        prepare
                                            .update(cx, |this, cx| this.prepare_speech(engine, cx))
                                            .ok();
                                    }),
                            )
                            .when(warm, |row| {
                                row.child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            Icon::new(IconName::CircleCheck)
                                                .size(px(14.))
                                                .text_color(success),
                                        )
                                        .child(
                                            div().text_sm().text_color(success).child("热备就绪"),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(border)
                            .p_2()
                            .text_sm()
                            .text_color(if warm { fg } else { muted })
                            .child(if message.is_empty() {
                                "尚未检查模型状态".to_string()
                            } else {
                                message.clone()
                            }),
                    )
                    .when(!warm, |col| {
                        col.child(
                            Button::new("speech-warm")
                                .small()
                                .primary()
                                .label("预热引擎")
                                .on_click(move |_, _, cx| {
                                    warm_entity.update(cx, |this, cx| this.warm_speech(cx)).ok();
                                }),
                        )
                    })
            })
            .keywords(["预热", "状态", "检查", "就绪"]),
        )
}
