//! 多设备自管同步的**合并内核**（无网络、无账号）。
//!
//! 数据仍然全在本地：用户用网盘 / Syncthing / U 盘把 `<data>/` 带到另一台机器，
//! 应用要做的是「两份快照怎么合」，而不是让对方整份覆盖。这里只放纯函数，
//! 不碰文件、不碰 UI；接入口见 `docs/sync.md`。
//!
//! 规则（第一版）：
//! - 按实体 id 合并；同一 id 比较 `updated_at`，较新的胜。
//! - 同 id 且 `updated_at` 相等但内容不同 → 视为两边各自改过：保留本地、
//!   记一条 conflict，远端那份由调用方另存留档。
//! - 增量字段不跟着「胜者」走：用时、按日用时取较大值，完成日志按时间并集去重。
//! - 删除靠墓碑传播：合并前先并两边墓碑，再剔除已删实体。
//! - 顺序字段（今日顺序、看板列顺序）取并集，本地顺序优先，远端新增追加在后。

use crate::now_ms;
use crate::snapshot::WorkbenchSnapshot;
use std::collections::{HashMap, HashSet};
use wb_domain::Project;

/// 一次合并做了什么。`conflicts` 是 `"task:<id>"` 这样的条目，供界面列清单。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MergeReport {
    pub added: usize,
    pub updated: usize,
    pub kept_local: usize,
    /// 因为墓碑被剔掉的本地条目（另一台机器已经删过它）。
    pub removed: usize,
    pub conflicts: Vec<String>,
}

impl MergeReport {
    pub fn is_clean(&self) -> bool {
        self.conflicts.is_empty()
    }
}

/// 把 `remote` 合并进 `local`（就地修改 `local`）。
pub fn merge_snapshot(local: &mut WorkbenchSnapshot, remote: WorkbenchSnapshot) -> MergeReport {
    let mut report = MergeReport::default();
    // 先并墓碑，再按墓碑剔掉两边的尸体：别的设备删掉的任务，不能因为「本地还有
    // 一份」就被合并带回来。实体在删除之后又被编辑（`updated_at > deleted_at`）
    // 则保留，视为「删了又改回来」。
    let now = now_ms();
    let tombstones = tombstone::merge_tombstones(&local.tombstones, &remote.tombstones, now);
    let index = tombstone::tombstone_index(&tombstones);
    let mut remote = remote;
    report.removed += tombstone::drop_dead(local, &index);
    tombstone::drop_dead_remote(&mut remote, &index);
    local.tombstones = tombstones;

    tasks::merge_tasks(local, remote.tasks, &mut report);
    merge_keyed(
        &mut local.projects,
        remote.projects,
        "project",
        |p: &Project| p.id.clone(),
        |p: &Project| p.updated_at,
        &mut report,
    );
    merge_keyed(
        &mut local.notes,
        remote.notes,
        "note",
        |n: &wb_domain::Note| n.id.clone(),
        |n: &wb_domain::Note| n.updated_at,
        &mut report,
    );
    merge_keyed(
        &mut local.timed_tasks,
        remote.timed_tasks,
        "timed-task",
        |t: &wb_domain::TimedTask| t.id.clone(),
        |t: &wb_domain::TimedTask| t.updated_at,
        &mut report,
    );
    merge_keyed(
        &mut local.agent_workspaces,
        remote.agent_workspaces,
        "workspace",
        |w: &wb_domain::AgentWorkspace| w.id.clone(),
        |w: &wb_domain::AgentWorkspace| w.updated_at,
        &mut report,
    );
    merge_keyed(
        &mut local.agent_threads,
        remote.agent_threads,
        "thread",
        |t: &wb_domain::AgentThread| t.id.clone(),
        |t: &wb_domain::AgentThread| t.updated_at,
        &mut report,
    );
    merge_keyed(
        &mut local.notifications,
        remote.notifications,
        "notification",
        |n: &wb_domain::AppNotification| n.id.clone(),
        |n: &wb_domain::AppNotification| n.updated_at,
        &mut report,
    );
    // 标签与执行记录没有 `updated_at`：按 id 并集，同 id 内容不同就记冲突。
    merge_untimed(
        &mut local.tags,
        remote.tags,
        "tag",
        |t: &wb_domain::Tag| t.id.clone(),
        &mut report,
    );
    merge_untimed(
        &mut local.timed_runs,
        remote.timed_runs,
        "timed-run",
        |r: &wb_domain::TimedRunRecord| r.id.clone(),
        &mut report,
    );
    merge_untimed(
        &mut local.agent_approvals,
        remote.agent_approvals,
        "approval",
        |a: &wb_domain::AgentApproval| a.id.clone(),
        &mut report,
    );
    merge_untimed(
        &mut local.agent_events,
        remote.agent_events,
        "event",
        |e: &wb_domain::AgentEvent| e.id.clone(),
        &mut report,
    );
    merge_untimed(
        &mut local.agent_messages,
        remote.agent_messages,
        "message",
        |m: &wb_domain::AgentMessage| m.id.clone(),
        &mut report,
    );

    // 桶是枚举、没有时间戳：本地为准。
    for (key, value) in remote.buckets {
        local.buckets.entry(key).or_insert(value);
    }
    merge_order(&mut local.today_order, remote.today_order);
    for (lane, ids) in remote.board_order {
        merge_order(local.board_order.entry(lane).or_default(), ids);
    }
    for (task_id, tags) in remote.task_tags {
        let entry = local.task_tags.entry(task_id).or_default();
        for tag in tags {
            if !entry.contains(&tag) {
                entry.push(tag);
            }
        }
    }

    local.notifications.sort_by_key(|n| n.created_at);
    // 通知和仓库侧的上限保持一致：留最新的 500 条。
    let excess = local.notifications.len().saturating_sub(500);
    if excess > 0 {
        local.notifications.drain(..excess);
    }
    local.timed_runs.sort_by_key(|r| r.ran_at);
    local.tasks.sort_by_key(|t| t.created_at);
    report
}

fn merge_keyed<T: Clone + PartialEq>(
    local: &mut Vec<T>,
    remote: Vec<T>,
    kind: &str,
    key: impl Fn(&T) -> String,
    updated_at: impl Fn(&T) -> i64,
    report: &mut MergeReport,
) {
    let mut by_id: HashMap<String, T> = local.drain(..).map(|item| (key(&item), item)).collect();
    for incoming in remote {
        let id = key(&incoming);
        match by_id.get(&id) {
            None => {
                report.added += 1;
                by_id.insert(id, incoming);
            }
            Some(current) => {
                if updated_at(&incoming) > updated_at(current) {
                    report.updated += 1;
                    by_id.insert(id, incoming);
                } else if updated_at(&incoming) < updated_at(current) {
                    report.kept_local += 1;
                } else if *current != incoming {
                    report.conflicts.push(format!("{kind}:{id}"));
                    report.kept_local += 1;
                } else {
                    report.kept_local += 1;
                }
            }
        }
    }
    *local = by_id.into_values().collect();
}

fn merge_untimed<T: Clone + PartialEq>(
    local: &mut Vec<T>,
    remote: Vec<T>,
    kind: &str,
    key: impl Fn(&T) -> String,
    report: &mut MergeReport,
) {
    let mut seen: HashMap<String, T> = local.drain(..).map(|item| (key(&item), item)).collect();
    for incoming in remote {
        let id = key(&incoming);
        match seen.get(&id) {
            None => {
                report.added += 1;
                seen.insert(id, incoming);
            }
            Some(current) if *current == incoming => {
                report.kept_local += 1;
            }
            Some(_) => {
                report.conflicts.push(format!("{kind}:{id}"));
                report.kept_local += 1;
            }
        }
    }
    *local = seen.into_values().collect();
}

fn merge_order(local: &mut Vec<String>, remote: Vec<String>) {
    let mut seen: HashSet<String> = local.iter().cloned().collect();
    for id in remote {
        if seen.insert(id.clone()) {
            local.push(id);
        }
    }
}

mod tasks;
mod tombstone;

pub use tasks::same_completion;

#[cfg(test)]
mod tests;
