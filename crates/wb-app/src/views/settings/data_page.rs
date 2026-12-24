//! 数据目录、备份与同步页。

use super::{SettingsPane, poke};
use crate::state::AppState;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub(in crate::views::settings) fn data_page(
    state: AppState,
    entity: WeakEntity<SettingsPane>,
    data_msg: String,
    sync_msg: String,
    status: Option<wb_store::DataDirStatus>,
) -> SettingPage {
    let data_dir = status
        .as_ref()
        .map(|item| item.current.to_string_lossy().to_string())
        .unwrap_or_else(|| "%APPDATA%\\my-workbench".into());
    let loc_hint = status
        .as_ref()
        .map(|item| {
            if item.via_env {
                "（环境变量 WB_DATA_DIR）".to_string()
            } else if item.via_redirect {
                "（已迁移）".to_string()
            } else {
                "（系统默认）".to_string()
            }
        })
        .unwrap_or_default();
    let can_restore = status
        .as_ref()
        .is_some_and(|item| item.via_redirect && !item.via_env);
    let tray_read = state.clone();
    let tray_write = state.clone();
    let tray_entity = entity.clone();
    let close_read = state.clone();
    let close_write = state;
    let close_entity = entity.clone();
    let backup = entity.clone();
    let backup_pick = entity.clone();
    let restore_pick = entity.clone();
    let migrate = entity.clone();
    let export_snapshot = entity.clone();
    let merge_snapshot = entity.clone();
    let cleanup_messages = entity.clone();
    let archive_done = entity.clone();
    let restore = entity.clone();
    SettingPage::new("数据")
        .icon(Icon::new(IconName::HardDrive))
        .resettable(false)
        .group(
            SettingGroup::new()
                .title("托盘")
                .in_nav(false)
                .item(
                    SettingItem::new(
                        "启用托盘图标",
                        SettingField::switch(
                            move |_| tray_read.with(|inner| inner.prefs.tray_enabled),
                            move |enabled, cx: &mut App| {
                                tray_write.with_mut(|inner| inner.prefs.tray_enabled = enabled);
                                tray_write.persist_prefs();
                                poke(&tray_entity, cx);
                            },
                        ),
                    )
                    .description("开关在下次启动后生效。"),
                )
                .item(
                    SettingItem::new(
                        "关闭时收到托盘",
                        SettingField::switch(
                            move |_| close_read.with(|inner| inner.prefs.close_to_tray),
                            move |enabled, cx: &mut App| {
                                close_write.with_mut(|inner| inner.prefs.close_to_tray = enabled);
                                close_write.persist_prefs();
                                poke(&close_entity, cx);
                            },
                        ),
                    )
                    .description("点窗口关闭会收进托盘。托盘菜单里的「退出」才结束进程。"),
                ),
        )
        .group(
            SettingGroup::new()
                .title("本机数据")
                .in_nav(false)
                .description(format!("数据目录：{data_dir}{loc_hint}"))
                .footer(|_, _| {
                    "备份包含工作台、偏好、主题和密钥，不含语音与 OCR 模型；备份包带 sha256 清单，恢复前会校验并在重启后生效。迁移会留下重定向，原目录保留。"
                })
                .item(
                    SettingItem::render(move |_, _, cx| {
                        let muted = cx.theme().muted_foreground;
                        let backup = backup.clone();
                        let backup_pick = backup_pick.clone();
                        let restore_pick = restore_pick.clone();
                        let migrate = migrate.clone();
                        let restore = restore.clone();
                        let cleanup_messages = cleanup_messages.clone();
                        let archive_done = archive_done.clone();
                        let data_msg = data_msg.clone();
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(
                                        Button::new("open-data-dir")
                                            .small()
                                            .label("打开数据目录")
                                            .on_click({
                                                let entity = entity.clone();
                                                move |_, _, cx| {
                                                    entity
                                                        .update(cx, |this, cx| {
                                                            this.open_data_dir(cx)
                                                        })
                                                        .ok();
                                                }
                                            }),
                                    )
                                    .child(
                                        Button::new("backup-data")
                                            .small()
                                            .primary()
                                            .label("一键备份")
                                            .on_click(move |_, _, cx| {
                                                backup
                                                    .update(cx, |this, cx| this.backup_data_here(cx))
                                                    .ok();
                                            }),
                                    )
                                    .child(
                                        Button::new("backup-data-pick")
                                            .small()
                                            .label("备份到…")
                                            .on_click(move |_, _, cx| {
                                                backup_pick
                                                    .update(cx, |this, cx| {
                                                        this.backup_data_pick(cx)
                                                    })
                                                    .ok();
                                            }),
                                    )
                                    .child(
                                        Button::new("migrate-data")
                                            .small()
                                            .label("迁移数据目录…")
                                            .on_click(move |_, _, cx| {
                                                migrate
                                                    .update(cx, |this, cx| {
                                                        this.migrate_data_pick(cx)
                                                    })
                                                    .ok();
                                            }),
                                    )
                                    .child(
                                        Button::new("restore-backup")
                                            .small()
                                            .label("从备份恢复…")
                                            .on_click(move |_, _, cx| {
                                                restore_pick
                                                    .update(cx, |this, cx| {
                                                        this.restore_data_pick(cx)
                                                    })
                                                    .ok();
                                            }),
                                    )
                                    .when(can_restore, |row| {
                                        row.child(
                                            Button::new("migrate-default")
                                                .small()
                                                .ghost()
                                                .label("迁回默认目录")
                                                .on_click(move |_, _, cx| {
                                                    restore
                                                        .update(cx, |this, cx| {
                                                            this.migrate_data_default(cx)
                                                        })
                                                        .ok();
                                                }),
                                        )
                                    }),
                            )
                            .child(
                                h_flex().gap_2().flex_wrap().child(
                                    Button::new("cleanup-messages")
                                        .small()
                                        .ghost()
                                        .label("清理 30 天前的会话正文")
                                        .on_click(move |_, _, cx| {
                                            cleanup_messages
                                                .update(cx, |this, cx| {
                                                    this.cleanup_old_messages_here(cx)
                                                })
                                                .ok();
                                        }),
                                ),
                            )
                            .child(
                                h_flex().gap_2().flex_wrap().child(
                                    Button::new("archive-done-tasks")
                                        .small()
                                        .ghost()
                                        .label("归档 6 个月前已完成的任务")
                                        .on_click(move |_, _, cx| {
                                            archive_done
                                                .update(cx, |this, cx| {
                                                    this.archive_old_done_tasks_here(cx)
                                                })
                                                .ok();
                                        }),
                                ),
                            )
                            .when(!data_msg.is_empty(), |col| {
                                col.child(div().text_sm().text_color(muted).child(data_msg))
                            })
                            .child(div().text_sm().child(format!(
                                "版本 {} · GPUI + gpui-kit",
                                env!("CARGO_PKG_VERSION")
                            )))
                    })
                    .keywords(["备份", "迁移", "版本", "数据目录"]),
                ),
        )
        .group(
            SettingGroup::new()
                .title("与另一台机器同步")
                .in_nav(false)
                .description(
                    "数据始终留在本地：用网盘、Syncthing 或 U 盘把快照带到另一台机器，在这里合并。\
                     合并按 id 与更新时间取新；删除会带着墓碑一起过去，不会在别处复活；\
                     两边改过同一项时保留本机、外部那份另存留档。",
                )
                .footer(|_, _| {
                    "也可以把导出的快照直接命名为 workbench.peer.json 放进对方的数据目录，\
                     对方下次启动会自动合并并在完成后改名留档。"
                })
                .item(
                    SettingItem::render(move |_, _, cx| {
                        let muted = cx.theme().muted_foreground;
                        let export_snapshot = export_snapshot.clone();
                        let merge_snapshot = merge_snapshot.clone();
                        let sync_msg = sync_msg.clone();
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(
                                        Button::new("export-snapshot")
                                            .small()
                                            .primary()
                                            .label("导出快照")
                                            .on_click(move |_, _, cx| {
                                                export_snapshot
                                                    .update(cx, |this, cx| {
                                                        this.export_snapshot_here(cx)
                                                    })
                                                    .ok();
                                            }),
                                    )
                                    .child(
                                        Button::new("merge-snapshot")
                                            .small()
                                            .label("从文件合并…")
                                            .on_click(move |_, _, cx| {
                                                merge_snapshot
                                                    .update(cx, |this, cx| {
                                                        this.merge_snapshot_pick(cx)
                                                    })
                                                    .ok();
                                            }),
                                    ),
                            )
                            .when(!sync_msg.is_empty(), |col| {
                                col.child(div().text_sm().text_color(muted).child(sync_msg))
                            })
                    })
                    .keywords(["同步", "合并", "多设备", "快照"]),
                ),
        )
}
