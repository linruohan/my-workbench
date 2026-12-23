//! 常规设置页。

use super::{SettingsPane, poke};
use crate::state::AppState;
use crate::style;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::*;

fn set_general(
    state: &AppState,
    entity: &WeakEntity<SettingsPane>,
    cx: &mut App,
    write: impl FnOnce(&mut wb_domain::GeneralPrefs),
) {
    state.with_mut(|inner| write(&mut inner.prefs.general));
    state.persist_prefs();
    poke(entity, cx);
}

fn remind_choices() -> Vec<(SharedString, SharedString)> {
    use wb_domain::{ReminderOptionId, remind_option_label};
    [
        ReminderOptionId::None,
        ReminderOptionId::AtStart,
        ReminderOptionId::M5,
        ReminderOptionId::M10,
        ReminderOptionId::M15,
        ReminderOptionId::M30,
        ReminderOptionId::H1,
    ]
    .into_iter()
    .map(|option| (option.as_str().into(), remind_option_label(option).into()))
    .collect()
}

pub(super) fn general_page(state: AppState, entity: WeakEntity<SettingsPane>) -> SettingPage {
    let office = state.with(|inner| inner.prefs.general.interface_mode != "focus");
    let name_state = state.clone();
    let name_write = state.clone();
    let name_entity = entity.clone();
    let shell_state = state.clone();
    let shell_write = state.clone();
    let shell_entity = entity.clone();
    let locale_state = state.clone();
    let locale_write = state.clone();
    let locale_entity = entity.clone();
    let mode_state = state.clone();
    let mode_write = state.clone();
    let mode_entity = entity.clone();
    let suggest_state = state.clone();
    let suggest_write = state.clone();
    let suggest_entity = entity.clone();
    let startup_state = state.clone();
    let startup_write = state.clone();
    let startup_entity = entity.clone();
    let window_state = state.clone();
    let window_write = state.clone();
    let window_entity = entity.clone();
    let hints_state = state.clone();
    let hints_write = state.clone();
    let hints_entity = entity.clone();
    let confirm_state = state.clone();
    let confirm_write = state.clone();
    let confirm_entity = entity.clone();
    let proxy_read = state.clone();
    let proxy_write = state.clone();
    let proxy_entity = entity.clone();
    let week_state = state.clone();
    let week_write = state.clone();
    let week_entity = entity.clone();
    let remind_state = state.clone();
    let remind_write = state.clone();
    let remind_entity = entity.clone();
    let note_state = state.clone();
    let note_write = state;
    let note_entity = entity;

    SettingPage::new("常规")
        .section("常规")
        .icon(Icon::new(IconName::Settings2))
        .default_open(true)
        .resettable(false)
        .title_suffix(|_, cx| {
            div()
                .px_2()
                .py(px(2.))
                .rounded_full()
                .text_xs()
                .border_1()
                .border_color(style::hairline(cx))
                .bg(style::raised(cx))
                .text_color(cx.theme().muted_foreground)
                .child("系统默认")
        })
        .group(
            SettingGroup::new()
                .item(
                    SettingItem::new(
                        "本地账号",
                        SettingField::input(
                            move |_| {
                                name_state
                                    .with(|inner| inner.prefs.general.display_name.clone())
                                    .into()
                            },
                            move |value: SharedString, cx: &mut App| {
                                let value = value.to_string();
                                set_general(&name_write, &name_entity, cx, |prefs| {
                                    prefs.display_name = if value.trim().is_empty() {
                                        "本地用户".into()
                                    } else {
                                        value.trim().to_string()
                                    };
                                });
                            },
                        ),
                    )
                    .description("仅保存在本机的显示名称，无云端登录"),
                )
                .item(
                    SettingItem::new(
                        "界面语言",
                        SettingField::dropdown(
                            vec![
                                ("system".into(), "系统默认".into()),
                                ("zh-CN".into(), "简体中文".into()),
                                ("en-US".into(), "English".into()),
                            ],
                            move |_| {
                                locale_state
                                    .with(|inner| inner.prefs.general.locale.clone())
                                    .into()
                            },
                            move |value: SharedString, cx: &mut App| {
                                let value = value.to_string();
                                set_general(&locale_write, &locale_entity, cx, |prefs| {
                                    prefs.locale = value;
                                });
                            },
                        ),
                    )
                    .description("选择应用界面的显示语言（文案国际化将逐步接入）"),
                )
                .item(
                    SettingItem::new(
                        "终端类型",
                        SettingField::dropdown(
                            vec![
                                ("auto".into(), "自动".into()),
                                ("bash".into(), "Bash".into()),
                                ("cmd".into(), "命令提示符".into()),
                                ("powershell".into(), "Windows PowerShell".into()),
                                ("pwsh".into(), "PowerShell 7".into()),
                                ("alacritty".into(), "Alacritty".into()),
                            ],
                            move |_| {
                                let value = shell_state
                                    .with(|inner| inner.prefs.general.terminal_shell.clone());
                                if value.is_empty() {
                                    "auto".into()
                                } else {
                                    value.into()
                                }
                            },
                            move |value: SharedString, cx: &mut App| {
                                let value = value.to_string();
                                set_general(&shell_write, &shell_entity, cx, |prefs| {
                                    prefs.terminal_shell = value;
                                });
                            },
                        ),
                    )
                    .description("右侧栏和会话里新开的终端使用这个程序。Alacritty 会打开独立窗口，其余在内嵌终端中运行。"),
                )
                .item(
                    SettingItem::new(
                        "界面模式",
                        SettingField::dropdown(
                            vec![
                                ("office".into(), "办公模式".into()),
                                ("focus".into(), "专注模式".into()),
                            ],
                            move |_| {
                                mode_state
                                    .with(|inner| inner.prefs.general.interface_mode.clone())
                                    .into()
                            },
                            move |value: SharedString, cx: &mut App| {
                                let value = value.to_string();
                                set_general(&mode_write, &mode_entity, cx, |prefs| {
                                    prefs.interface_mode = value;
                                });
                            },
                        ),
                    )
                    .description("办公模式侧重今日与结果；专注模式展示更多计划细节与元信息"),
                )
                .item(
                    SettingItem::new(
                        "主动任务推荐",
                        SettingField::switch(
                            move |_| {
                                suggest_state.with(|inner| {
                                    inner.prefs.general.interface_mode != "focus"
                                        && inner.prefs.general.proactive_suggestions
                                })
                            },
                            move |enabled, cx: &mut App| {
                                set_general(&suggest_write, &suggest_entity, cx, |prefs| {
                                    prefs.proactive_suggestions = enabled;
                                });
                            },
                        ),
                    )
                    .description("根据计划与未排期任务给出今日建议（仅办公模式）")
                    .disabled(!office),
                ),
        )
        .group(
            SettingGroup::new()
                .title("启动与工作区")
                .in_nav(false)
                .item(
                    SettingItem::new(
                        "启动打开",
                        SettingField::dropdown(
                            vec![
                                ("today".into(), "今日".into()),
                                ("inbox".into(), "收件箱".into()),
                                ("planner".into(), "计划".into()),
                                ("timed".into(), "定时任务".into()),
                                ("knowledge".into(), "知识库".into()),
                                ("session".into(), "会话".into()),
                            ],
                            move |_| {
                                {
                                    let view = startup_state
                                        .with(|inner| inner.prefs.general.startup_view.clone());
                                    if view == "agent" {
                                        "session".into()
                                    } else {
                                        view.into()
                                    }
                                }
                            },
                            move |value: SharedString, cx: &mut App| {
                                let value = value.to_string();
                                set_general(&startup_write, &startup_entity, cx, |prefs| {
                                    prefs.startup_view = value;
                                });
                            },
                        ),
                    )
                    .description("启动应用后默认进入的视图"),
                )
                .item(
                    SettingItem::new(
                        "窗口恢复",
                        SettingField::dropdown(
                            vec![
                                ("default".into(), "默认".into()),
                                ("maximized".into(), "最大化".into()),
                                ("remember".into(), "记住上次".into()),
                            ],
                            move |_| {
                                window_state
                                    .with(|inner| inner.prefs.general.window_restore.clone())
                                    .into()
                            },
                            move |value: SharedString, cx: &mut App| {
                                let value = value.to_string();
                                set_general(&window_write, &window_entity, cx, |prefs| {
                                    prefs.window_restore = value;
                                });
                            },
                        ),
                    )
                    .description("下次启动时的窗口状态；「记住上次」暂与默认相同"),
                )
                .item(SettingItem::new(
                    "显示操作提示",
                    SettingField::switch(
                        move |_| hints_state.with(|inner| inner.prefs.general.show_empty_hints),
                        move |enabled, cx: &mut App| {
                            set_general(&hints_write, &hints_entity, cx, |prefs| {
                                prefs.show_empty_hints = enabled;
                            });
                        },
                    ),
                ))
                .item(SettingItem::new(
                    "删除前确认",
                    SettingField::switch(
                        move |_| {
                            confirm_state.with(|inner| inner.prefs.general.confirm_before_delete)
                        },
                        move |enabled, cx: &mut App| {
                            set_general(&confirm_write, &confirm_entity, cx, |prefs| {
                                prefs.confirm_before_delete = enabled;
                            });
                        },
                    ),
                )),
        )
        .group(
            SettingGroup::new()
                .title("日程与提醒")
                .in_nav(false)
                .item(SettingItem::new(
                    "一周起始日",
                    SettingField::dropdown(
                        vec![
                            ("monday".into(), "周一".into()),
                            ("sunday".into(), "周日".into()),
                        ],
                        move |_| {
                            week_state
                                .with(|inner| inner.prefs.general.week_starts_on.clone())
                                .into()
                        },
                        move |value: SharedString, cx: &mut App| {
                            let value = value.to_string();
                            set_general(&week_write, &week_entity, cx, |prefs| {
                                prefs.week_starts_on = value;
                            });
                        },
                    ),
                ))
                .item(SettingItem::new(
                    "默认提醒偏移",
                    SettingField::dropdown(
                        remind_choices(),
                        move |_| {
                            let raw = remind_state
                                .with(|inner| inner.prefs.general.default_remind.clone());
                            if wb_domain::ReminderOptionId::parse(&raw).is_some() {
                                raw.into()
                            } else {
                                "m15".into()
                            }
                        },
                        move |value: SharedString, cx: &mut App| {
                            let value = value.to_string();
                            set_general(&remind_write, &remind_entity, cx, |prefs| {
                                prefs.default_remind = value;
                            });
                        },
                    ),
                )),
        )
        .group(
            SettingGroup::new().title("知识库").in_nav(false).item(
                SettingItem::new(
                    "记住上次笔记",
                    SettingField::switch(
                        move |_| note_state.with(|inner| inner.prefs.general.remember_last_note),
                        move |enabled, cx: &mut App| {
                            set_general(&note_write, &note_entity, cx, |prefs| {
                                prefs.remember_last_note = enabled;
                            });
                        },
                    ),
                )
                .description("进入知识库时优先打开最近编辑的笔记"),
            ),
        )
        .group(
            SettingGroup::new().title("网络").in_nav(false).item(
                SettingItem::new(
                    "HTTP 代理",
                    SettingField::input(
                        move |_| {
                            proxy_read
                                .with(|inner| inner.prefs.http_proxy.clone().unwrap_or_default())
                                .into()
                        },
                        move |value: SharedString, cx: &mut App| {
                            proxy_write.with_mut(|inner| {
                                inner.prefs.http_proxy = if value.trim().is_empty() {
                                    None
                                } else {
                                    Some(value.trim().to_string())
                                };
                            });
                            proxy_write.persist_prefs();
                            poke(&proxy_entity, cx);
                        },
                    ),
                )
                .description(
                    "只影响工作台自己发出的请求。例如 http://127.0.0.1:7890，留空则不走代理。",
                ),
            ),
        )
}
