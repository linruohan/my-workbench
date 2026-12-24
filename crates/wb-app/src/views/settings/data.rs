//! 数据目录备份、迁移与快照操作。

use super::SettingsPane;
use gpui_kit::*;
use std::path::PathBuf;

impl SettingsPane {
    /// 在后台读取数据目录状态，渲染只套用这份缓存。
    pub(in crate::views::settings) fn refresh_data_dir_status(&mut self, cx: &mut Context<Self>) {
        self.data_dir_gen = self.data_dir_gen.wrapping_add(1);
        let generation = self.data_dir_gen;
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async { wb_store::data_dir_status().ok() })
                .await;
            this.update(cx, |this, cx| {
                if this.data_dir_gen != generation {
                    return;
                }
                this.data_dir_status = status;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 打开当前数据目录。缓存未就绪时先在后台解析路径。
    pub(in crate::views::settings) fn open_data_dir(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = self
            .data_dir_status
            .as_ref()
            .map(|status| status.current.clone())
        {
            cx.open_with_system(&dir);
            return;
        }
        cx.spawn(async move |this, cx| {
            let dir = cx
                .background_executor()
                .spawn(async { wb_store::resolve_data_dir().ok() })
                .await;
            this.update(cx, |_, cx| {
                if let Some(dir) = dir {
                    cx.open_with_system(&dir);
                }
            })
            .ok();
        })
        .detach();
    }

    /// 把 6 个月前完成的任务归档到 `<数据目录>/archive/done-tasks-<stamp>.json`；
    /// 仓库侧走 `delete_task`（带删除墓碑），多设备同步时不会把旧任务又带回来。
    pub(in crate::views::settings) fn archive_old_done_tasks_here(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        const ARCHIVE_AGE_MS: i64 = 6 * 30 * 24 * 3600 * 1000;
        self.data_msg = "正在归档已完成任务…".into();
        cx.notify();
        let state = self.state.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    if state.try_absorb_disk_writes().is_err() {
                        anyhow::bail!("合并磁盘数据失败，归档已取消");
                    }
                    let cutoff = wb_store::now_ms() - ARCHIVE_AGE_MS;
                    let tasks = state.with(|s| s.repo.archivable_done_tasks(cutoff));
                    let report = wb_store::write_done_tasks_archive(&tasks, cutoff)?;
                    if report.archived > 0 {
                        let archived_ids: std::collections::HashSet<_> =
                            tasks.iter().map(|task| task.id.clone()).collect();
                        state.with_mut(|s| {
                            for task in s.repo.archivable_done_tasks(cutoff) {
                                if archived_ids.contains(&task.id) {
                                    s.repo.delete_task(&task.id);
                                }
                            }
                        });
                    }
                    Ok::<_, anyhow::Error>(report)
                })
                .await;
            this.update(cx, |this, cx| {
                this.data_msg = match outcome {
                    Ok(report) if report.archived > 0 => {
                        crate::state::persist_in_background(this.state.clone(), cx);
                        let path = report
                            .path
                            .as_deref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default();
                        format!(
                            "已归档 {} 个 6 个月前完成的任务到 {path}（原文件可从备份 / 副本里找回）",
                            report.archived
                        )
                    }
                    Ok(_) => "没有 6 个月前已完成的任务需要归档".into(),
                    Err(e) => format!("归档失败：{e}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 清理 30 天前的会话正文（保留最近上下文）；每日备份在写盘前已存过旧内容。
    pub(in crate::views::settings) fn cleanup_old_messages_here(&mut self, cx: &mut Context<Self>) {
        const CLEANUP_AGE_MS: i64 = 30 * 24 * 3600 * 1000;
        let cutoff = wb_store::now_ms() - CLEANUP_AGE_MS;
        let removed = self
            .state
            .with_mut(|s| s.repo.prune_agent_messages_before(cutoff));
        if removed > 0 {
            crate::state::persist_in_background(self.state.clone(), cx);
        }
        self.data_msg = if removed > 0 {
            format!("已清理 {removed} 条 30 天前的会话正文（清理前的数据保留在每日备份里）")
        } else {
            "没有早于 30 天的会话正文需要清理".into()
        };
        cx.notify();
    }

    pub(in crate::views::settings) fn backup_data_here(&mut self, cx: &mut Context<Self>) {
        self.spawn_backup(cx, None);
    }

    pub(in crate::views::settings) fn backup_data_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, parent, cx| match parent {
            Some(parent) => this.spawn_backup(cx, Some(parent)),
            None => {
                this.data_msg = "已取消选择备份目录".into();
                cx.notify();
            }
        });
    }

    fn spawn_backup(&mut self, cx: &mut Context<Self>, dest_parent: Option<PathBuf>) {
        self.data_msg = "正在备份…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match dest_parent {
                        Some(parent) => wb_store::backup_core_data_to(&parent),
                        None => wb_store::backup_core_data(),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.data_msg = match result {
                    Ok(dest) => {
                        cx.open_with_system(&dest);
                        format!("已备份到 {}", dest.display())
                    }
                    Err(e) => format!("备份失败：{e}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::views::settings) fn restore_data_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, backup, cx| match backup {
            Some(dir) => this.spawn_restore(cx, dir),
            None => {
                this.data_msg = "已取消选择备份目录".into();
                cx.notify();
            }
        });
    }

    fn spawn_restore(&mut self, cx: &mut Context<Self>, backup: PathBuf) {
        self.data_msg = "正在校验备份…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { wb_store::stage_restore_from(&backup) })
                .await;
            this.update(cx, |this, cx| {
                this.data_msg = match result {
                    Ok(report) => format!(
                        "已校验并暂存 {} 个文件（备份于 {}）；重启应用后生效，当前数据会另存为 pre-restore-*。",
                        report.files,
                        wb_domain::format_local_stamp(report.created_at)
                    ),
                    Err(e) => format!("恢复失败：{e}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::views::settings) fn migrate_data_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, dest, cx| match dest {
            Some(dest) => this.spawn_migrate(cx, dest),
            None => {
                this.data_msg = "已取消选择迁移目标".into();
                cx.notify();
            }
        });
    }

    fn spawn_migrate(&mut self, cx: &mut Context<Self>, dest: PathBuf) {
        self.data_msg = "正在迁移数据目录…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { wb_store::migrate_data_dir_to(&dest) })
                .await;
            this.update(cx, |this, cx| {
                this.data_msg = match result {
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
                };
                this.refresh_data_dir_status(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 导出当前快照到 `exports/`，交给网盘或拷到另一台机器。
    pub(in crate::views::settings) fn export_snapshot_here(&mut self, cx: &mut Context<Self>) {
        self.sync_msg = "正在导出快照…".into();
        cx.notify();
        let state = self.state.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let snap = state.with(|s| s.repo.export_snapshot());
                    let stamp = wb_domain::format_local_stamp(wb_store::now_ms());
                    wb_store::ensure_data_dir().map(|dir| {
                        let dest = dir
                            .join(wb_store::EXPORTS_DIR)
                            .join(format!("workbench-snapshot-{stamp}.json"));
                        wb_store::export_snapshot_to(&dest, &snap).map(|bytes| (dest, bytes))
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                this.sync_msg = match result {
                    Ok(Ok((dest, bytes))) => {
                        cx.open_with_system(&dest);
                        format!("已导出快照（{bytes} 字节）到 {}", dest.display())
                    }
                    Ok(Err(e)) => format!("导出快照失败：{e}"),
                    Err(e) => format!("导出快照失败：{e}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 选一份外部快照文件并合并进当前数据（不是覆盖）。
    pub(in crate::views::settings) fn merge_snapshot_pick(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_file(cx, |this, picked, cx| match picked {
            Some(path) => this.spawn_merge(cx, path),
            None => {
                this.sync_msg = "已取消选择快照文件".into();
                cx.notify();
            }
        });
    }

    fn spawn_merge(&mut self, cx: &mut Context<Self>, path: PathBuf) {
        self.sync_msg = "正在合并快照…".into();
        cx.notify();
        let state = self.state.clone();
        cx.spawn(async move |this, cx| {
            let path_for_job = path.clone();
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    if state.try_absorb_disk_writes().is_err() {
                        anyhow::bail!("合并磁盘数据失败，已取消从文件合并");
                    }
                    let remote = wb_store::read_snapshot_file(&path_for_job)?;
                    let report = merge_remote_without_holding_state(&state, remote.clone());
                    let conflict = if report.conflicts.is_empty() {
                        None
                    } else {
                        wb_store::write_peer_conflict_copy(&remote)
                    };
                    Ok::<_, anyhow::Error>((report, conflict))
                })
                .await;
            this.update(cx, |this, cx| {
                this.sync_msg = match outcome {
                    Ok((report, conflict)) => {
                        crate::state::persist_in_background(this.state.clone(), cx);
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
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::views::settings) fn migrate_data_default(&mut self, cx: &mut Context<Self>) {
        self.data_msg = "正在迁回默认目录…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { wb_store::migrate_data_dir_to_default() })
                .await;
            this.update(cx, |this, cx| {
                this.data_msg = match result {
                    Ok(report) => format!(
                        "已迁回默认目录（{} 个文件）：{}",
                        report.copied_files,
                        report.destination.display()
                    ),
                    Err(e) => format!("迁回默认失败：{e}"),
                };
                this.refresh_data_dir_status(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// 从文件合并时先在锁外算结果；界面若同时改了仓库，丢掉这份结果再试。
fn merge_remote_without_holding_state(
    state: &crate::state::AppState,
    remote: wb_store::WorkbenchSnapshot,
) -> wb_store::MergeReport {
    const RETRY: usize = 8;
    for _ in 0..RETRY {
        let (revision, mut local) =
            state.with(|s| (s.repo.data_revision(), s.repo.export_snapshot()));
        let report = wb_store::merge_snapshot(&mut local, remote.clone());
        let applied = state.with_mut(|s| {
            if s.repo.data_revision() != revision {
                return false;
            }
            s.repo.import_snapshot(local);
            s.repo.mark_dirty();
            s.repo.mark_agent_messages_dirty();
            true
        });
        if applied {
            return report;
        }
    }
    state.with_mut(|s| wb_store::merge_remote_snapshot(&mut s.repo, remote))
}
