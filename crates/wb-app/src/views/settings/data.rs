//! 数据目录备份、迁移与快照操作。

use super::SettingsPane;
use gpui_kit::*;

impl SettingsPane {
    /// 把 6 个月前完成的任务归档到 `<数据目录>/archive/done-tasks-<stamp>.json`；
    /// 仓库侧走 `delete_task`（带删除墓碑），多设备同步时不会把旧任务又带回来。
    pub(in crate::views::settings) fn archive_old_done_tasks_here(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        const ARCHIVE_AGE_MS: i64 = 6 * 30 * 24 * 3600 * 1000;
        let cutoff = wb_domain::now_ms() - ARCHIVE_AGE_MS;
        match self
            .state
            .with_mut(|s| wb_store::archive_done_tasks(&mut s.repo, cutoff))
        {
            Ok(report) if report.archived > 0 => {
                self.state.persist_if_dirty();
                let path = report
                    .path
                    .as_deref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                self.data_msg = format!(
                    "已归档 {} 个 6 个月前完成的任务到 {path}（原文件可从备份 / 副本里找回）",
                    report.archived
                );
            }
            Ok(_) => self.data_msg = "没有 6 个月前已完成的任务需要归档".into(),
            Err(e) => self.data_msg = format!("归档失败：{e}"),
        }
        cx.notify();
    }

    /// 清理 30 天前的会话正文（保留最近上下文）；每日备份在写盘前已存过旧内容。
    pub(in crate::views::settings) fn cleanup_old_messages_here(&mut self, cx: &mut Context<Self>) {
        const CLEANUP_AGE_MS: i64 = 30 * 24 * 3600 * 1000;
        let cutoff = wb_domain::now_ms() - CLEANUP_AGE_MS;
        let removed = self
            .state
            .with_mut(|s| s.repo.prune_agent_messages_before(cutoff));
        if removed > 0 {
            self.state.persist_if_dirty();
        }
        self.data_msg = if removed > 0 {
            format!("已清理 {removed} 条 30 天前的会话正文（清理前的数据保留在每日备份里）")
        } else {
            "没有早于 30 天的会话正文需要清理".into()
        };
        cx.notify();
    }

    pub(in crate::views::settings) fn backup_data_here(&mut self, cx: &mut Context<Self>) {
        self.data_msg = match wb_store::backup_core_data() {
            Ok(dest) => {
                cx.open_with_system(&dest);
                format!("已备份到 {}", dest.display())
            }
            Err(e) => format!("备份失败：{e}"),
        };
        cx.notify();
    }

    pub(in crate::views::settings) fn backup_data_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, parent, cx| {
            this.data_msg = match parent {
                Some(parent) => match wb_store::backup_core_data_to(&parent) {
                    Ok(dest) => {
                        cx.open_with_system(&dest);
                        format!("已备份到 {}", dest.display())
                    }
                    Err(e) => format!("备份失败：{e}"),
                },
                None => "已取消选择备份目录".into(),
            };
            cx.notify();
        });
    }

    pub(in crate::views::settings) fn restore_data_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, backup, cx| {
            this.data_msg = match backup {
                Some(dir) => match wb_store::stage_restore_from(&dir) {
                    Ok(report) => format!(
                        "已校验并暂存 {} 个文件（备份于 {}）；重启应用后生效，当前数据会另存为 pre-restore-*。",
                        report.files,
                        wb_domain::format_local_stamp(report.created_at)
                    ),
                    Err(e) => format!("恢复失败：{e}"),
                },
                None => "已取消选择备份目录".into(),
            };
            cx.notify();
        });
    }

    pub(in crate::views::settings) fn migrate_data_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, dest, cx| {
            this.data_msg = match dest {
                Some(dest) => match wb_store::migrate_data_dir_to(&dest) {
                    Ok(report) => {
                        cx.open_with_system(&report.destination);
                        format!(
                            "已迁移 {} 个文件到 {}{}",
                            report.copied_files,
                            report.destination.display(),
                            if report.redirect_written {
                                "；下次启动将使用新目录（原目录未删除）"
                            } else {
                                "；已恢复为默认目录"
                            }
                        )
                    }
                    Err(e) => format!("迁移失败：{e}"),
                },
                None => "已取消选择迁移目标".into(),
            };
            cx.notify();
        });
    }

    /// 导出当前快照到 `exports/`，交给网盘或拷到另一台机器。
    pub(in crate::views::settings) fn export_snapshot_here(&mut self, cx: &mut Context<Self>) {
        let snap = self.state.with(|s| s.repo.export_snapshot());
        let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
        let result = wb_store::ensure_data_dir().map(|dir| {
            let dest = dir
                .join(wb_store::EXPORTS_DIR)
                .join(format!("workbench-snapshot-{stamp}.json"));
            wb_store::export_snapshot_to(&dest, &snap).map(|bytes| (dest, bytes))
        });
        self.sync_msg = match result {
            Ok(Ok((dest, bytes))) => {
                cx.open_with_system(&dest);
                format!("已导出快照（{bytes} 字节）到 {}", dest.display())
            }
            Ok(Err(e)) => format!("导出快照失败：{e}"),
            Err(e) => format!("导出快照失败：{e}"),
        };
        cx.notify();
    }

    /// 选一份外部快照文件并合并进当前数据（不是覆盖）。
    pub(in crate::views::settings) fn merge_snapshot_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_file(cx, |this, picked, cx| {
            this.sync_msg = match picked {
                Some(path) => {
                    let outcome = this
                        .state
                        .with_mut(|s| wb_store::merge_snapshot_from_file(&mut s.repo, &path));
                    match outcome {
                        Ok((report, conflict)) => {
                            let mut line = format!(
                                "已合并 {}：新增 {} / 更新 {} / 本机删除 {} / 冲突 {}。",
                                path.display(),
                                report.added,
                                report.updated,
                                report.removed,
                                report.conflicts.len()
                            );
                            if let Some(copy) = conflict {
                                line.push_str(&format!(
                                    "两边改过同一项，本机版本保留，外部那份另存为 {}。",
                                    copy.display()
                                ));
                            }
                            line
                        }
                        Err(e) => format!("合并失败：{e}"),
                    }
                }
                None => "已取消选择快照文件".into(),
            };
            cx.notify();
        });
    }

    pub(in crate::views::settings) fn migrate_data_default(&mut self, cx: &mut Context<Self>) {
        self.data_msg = match wb_store::migrate_data_dir_to_default() {
            Ok(report) => format!(
                "已迁回默认目录（{} 个文件）：{}",
                report.copied_files,
                report.destination.display()
            ),
            Err(e) => format!("迁回默认失败：{e}"),
        };
        cx.notify();
    }
}
