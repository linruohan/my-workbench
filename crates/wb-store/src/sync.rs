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
//! - 删除**不传播**：快照里没有墓碑，远端会把本地删掉的项带回来。见文档。
//! - 顺序字段（今日顺序、看板列顺序）取并集，本地顺序优先，远端新增追加在后。

use crate::snapshot::WorkbenchSnapshot;
use std::collections::{HashMap, HashSet};
use wb_domain::{Project, Task, TaskCompletion, Tombstone, TombstoneKind, now_ms};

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
    let tombstones = merge_tombstones(&local.tombstones, &remote.tombstones, now);
    let index = tombstone_index(&tombstones);
    let mut remote = remote;
    report.removed += drop_dead(local, &index);
    drop_dead_remote(&mut remote, &index);
    local.tombstones = tombstones;

    merge_tasks(local, remote.tasks, &mut report);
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

/// 两边墓碑取并集：同一条删除保留最晚的时间；顺手清理过期条目。
fn merge_tombstones(local: &[Tombstone], remote: &[Tombstone], now: i64) -> Vec<Tombstone> {
    let mut by_key: HashMap<(TombstoneKind, String), i64> = HashMap::new();
    for stone in local.iter().chain(remote.iter()) {
        let entry = by_key
            .entry((stone.kind, stone.id.clone()))
            .or_insert(stone.deleted_at);
        *entry = (*entry).max(stone.deleted_at);
    }
    crate::prune_tombstones_at(
        by_key
            .into_iter()
            .map(|((kind, id), deleted_at)| Tombstone {
                kind,
                id,
                deleted_at,
            })
            .collect(),
        now,
    )
}

fn tombstone_index(tombstones: &[Tombstone]) -> HashMap<(TombstoneKind, String), i64> {
    tombstones
        .iter()
        .map(|t| ((t.kind, t.id.clone()), t.deleted_at))
        .collect()
}

fn is_dead(
    index: &HashMap<(TombstoneKind, String), i64>,
    kind: TombstoneKind,
    id: &str,
    updated_at: Option<i64>,
) -> bool {
    match index.get(&(kind, id.to_string())) {
        // 没有时间戳的实体（标签）：墓碑一到就删，id 唯一，不存在“改回来”。
        Some(&deleted_at) => updated_at.is_none_or(|updated| updated <= deleted_at),
        None => false,
    }
}

/// 剔掉本地已被墓碑判死的条目，返回剔掉的数量；同时清掉指向它们的引用。
fn drop_dead(snap: &mut WorkbenchSnapshot, index: &HashMap<(TombstoneKind, String), i64>) -> usize {
    let mut removed = 0usize;
    removed += snap.tasks.len()
        - retain_dead(&mut snap.tasks, index, TombstoneKind::Task, |t| {
            (&t.id, Some(t.updated_at))
        });
    removed += snap.projects.len()
        - retain_dead(&mut snap.projects, index, TombstoneKind::Project, |p| {
            (&p.id, Some(p.updated_at))
        });
    removed += snap.notes.len()
        - retain_dead(&mut snap.notes, index, TombstoneKind::Note, |n| {
            (&n.id, Some(n.updated_at))
        });
    removed += snap.timed_tasks.len()
        - retain_dead(
            &mut snap.timed_tasks,
            index,
            TombstoneKind::TimedTask,
            |t| (&t.id, Some(t.updated_at)),
        );
    removed +=
        snap.tags.len() - retain_dead(&mut snap.tags, index, TombstoneKind::Tag, |t| (&t.id, None));
    removed += snap.agent_threads.len()
        - retain_dead(
            &mut snap.agent_threads,
            index,
            TombstoneKind::AgentThread,
            |t| (&t.id, Some(t.updated_at)),
        );
    removed += snap.agent_workspaces.len()
        - retain_dead(
            &mut snap.agent_workspaces,
            index,
            TombstoneKind::AgentWorkspace,
            |w| (&w.id, Some(w.updated_at)),
        );

    // 引用清理只针对墓碑点名的任务：父任务被删了，子任务挂回收件箱顶层；
    // 顺序与标签关系跟着走。别顺手清“不在列表里”的 id —— 那是历史脏数据，
    // 不该由一次合并悄悄修掉。
    let dead_tasks = tombstoned_ids(index, TombstoneKind::Task);
    for task in snap.tasks.iter_mut() {
        if let Some(parent) = &task.parent_id
            && dead_tasks.contains(parent)
        {
            task.parent_id = None;
        }
    }
    snap.today_order.retain(|id| !dead_tasks.contains(id));
    for lane in snap.board_order.values_mut() {
        lane.retain(|id| !dead_tasks.contains(id));
    }
    snap.task_tags.retain(|id, _| !dead_tasks.contains(id));

    let dead_threads: HashSet<String> = tombstoned_ids(index, TombstoneKind::AgentThread);
    snap.agent_approvals
        .retain(|a| !dead_threads.contains(&a.thread_id));
    snap.agent_events
        .retain(|e| !dead_threads.contains(&e.thread_id));
    snap.agent_messages
        .retain(|m| !dead_threads.contains(&m.thread_id));

    let dead_timed: HashSet<String> = tombstoned_ids(index, TombstoneKind::TimedTask);
    snap.timed_runs
        .retain(|run| !dead_timed.contains(&run.task_id));
    removed
}

fn tombstoned_ids(
    index: &HashMap<(TombstoneKind, String), i64>,
    kind: TombstoneKind,
) -> HashSet<String> {
    index
        .keys()
        .filter(|(k, _)| *k == kind)
        .map(|(_, id)| id.clone())
        .collect()
}

/// 对远端做同一件事：判死的条目不进合并，也就不会贡献“新增/更新”计数。
fn drop_dead_remote(snap: &mut WorkbenchSnapshot, index: &HashMap<(TombstoneKind, String), i64>) {
    snap.tasks
        .retain(|t| !is_dead(index, TombstoneKind::Task, &t.id, Some(t.updated_at)));
    snap.projects
        .retain(|p| !is_dead(index, TombstoneKind::Project, &p.id, Some(p.updated_at)));
    snap.notes
        .retain(|n| !is_dead(index, TombstoneKind::Note, &n.id, Some(n.updated_at)));
    snap.timed_tasks
        .retain(|t| !is_dead(index, TombstoneKind::TimedTask, &t.id, Some(t.updated_at)));
    snap.tags
        .retain(|t| !is_dead(index, TombstoneKind::Tag, &t.id, None));
    snap.agent_threads
        .retain(|t| !is_dead(index, TombstoneKind::AgentThread, &t.id, Some(t.updated_at)));
    snap.agent_workspaces.retain(|w| {
        !is_dead(
            index,
            TombstoneKind::AgentWorkspace,
            &w.id,
            Some(w.updated_at),
        )
    });
    let dead_tasks = tombstoned_ids(index, TombstoneKind::Task);
    snap.today_order.retain(|id| !dead_tasks.contains(id));
    for lane in snap.board_order.values_mut() {
        lane.retain(|id| !dead_tasks.contains(id));
    }
    snap.task_tags.retain(|id, _| !dead_tasks.contains(id));
}

/// 按墓碑过滤一个列表，返回保留下来的数量。
fn retain_dead<T>(
    items: &mut Vec<T>,
    index: &HashMap<(TombstoneKind, String), i64>,
    kind: TombstoneKind,
    key: impl Fn(&T) -> (&String, Option<i64>),
) -> usize {
    items.retain(|item| {
        let (id, updated_at) = key(item);
        !is_dead(index, kind, id, updated_at)
    });
    items.len()
}

/// 任务合并：胜者决定计划/标题等字段，用时与完成日志按「两边取大/取并」。
fn merge_tasks(local: &mut WorkbenchSnapshot, remote: Vec<Task>, report: &mut MergeReport) {
    let mut by_id: HashMap<String, Task> = local
        .tasks
        .drain(..)
        .map(|task| (task.id.clone(), task))
        .collect();
    for incoming in remote {
        match by_id.get(&incoming.id) {
            None => {
                report.added += 1;
                by_id.insert(incoming.id.clone(), incoming);
            }
            Some(current) => {
                let same_version = incoming.updated_at == current.updated_at;
                if same_version && incoming != *current {
                    report.conflicts.push(format!("task:{}", incoming.id));
                    report.kept_local += 1;
                } else if incoming.updated_at > current.updated_at {
                    report.updated += 1;
                } else {
                    report.kept_local += 1;
                }
                // 胜者决定标题/计划等字段；无论谁胜，累计字段都要合起来：
                // 另一台机器也在记用时、也在勾重复任务。
                let merged = if incoming.updated_at > current.updated_at {
                    merge_task_fields(incoming, current)
                } else {
                    merge_task_fields(current.clone(), &incoming)
                };
                by_id.insert(merged.id.clone(), merged);
            }
        }
    }
    local.tasks = by_id.into_values().collect();
}

fn merge_task_fields(mut base: Task, other: &Task) -> Task {
    if other.time_spent > base.time_spent {
        base.time_spent = other.time_spent;
    }
    for (day, spent) in &other.time_spent_on_day {
        let entry = base.time_spent_on_day.entry(day.clone()).or_insert(0);
        if *spent > *entry {
            *entry = *spent;
        }
    }
    let mut seen: HashSet<i64> = base.completion_log.iter().map(|c| c.done_at).collect();
    for entry in &other.completion_log {
        if seen.insert(entry.done_at) {
            base.completion_log.push(entry.clone());
        }
    }
    base.completion_log.sort_by_key(|c| c.done_at);
    base.completion_log.truncate(50);
    base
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

/// 判断一个完成任务是否可以和另一个合并（测试与调用方做断言用）。
pub fn same_completion(a: &TaskCompletion, b: &TaskCompletion) -> bool {
    a.done_at == b.done_at
}

#[cfg(test)]
mod tests {
    use super::*;
    use wb_domain::{create_task_draft, now_ms};

    fn task(title: &str, updated_at: i64) -> Task {
        let mut task = create_task_draft(title, None, None, Some(updated_at));
        task.updated_at = updated_at;
        task
    }

    fn tombstone(kind: TombstoneKind, id: &str, deleted_at: i64) -> Tombstone {
        Tombstone {
            kind,
            id: id.to_string(),
            deleted_at,
        }
    }

    #[test]
    fn remote_stale_task_stays_deleted() {
        // A 删了任务，B 没删还留着一份旧副本。合并后它不能复活。
        let now = now_ms();
        let mut local = WorkbenchSnapshot {
            tasks: Vec::new(),
            tombstones: vec![tombstone(TombstoneKind::Task, "t1", now - 1_000)],
            ..Default::default()
        };
        let mut stale = task("旧任务", now - 5_000);
        stale.id = "t1".into();
        let remote = WorkbenchSnapshot {
            tasks: vec![stale],
            ..Default::default()
        };

        let report = merge_snapshot(&mut local, remote);
        assert!(local.tasks.is_empty(), "墓碑之后不该再出现");
        assert_eq!(report.added, 0);
        assert_eq!(report.removed, 0);
        // 墓碑并集保留下来，下一次合并仍然生效。
        assert_eq!(local.tombstones.len(), 1);
        assert_eq!(local.tombstones[0].deleted_at, now - 1_000);
    }

    #[test]
    fn local_copy_is_removed_by_remote_tombstone() {
        let now = now_ms();
        let mut local = WorkbenchSnapshot::default();
        local.tasks.push(task("我这边还在", now - 5_000));
        let remote = WorkbenchSnapshot {
            tombstones: vec![tombstone(
                TombstoneKind::Task,
                &local.tasks[0].id,
                now - 1_000,
            )],
            ..Default::default()
        };

        let report = merge_snapshot(&mut local, remote);
        assert!(local.tasks.is_empty());
        assert_eq!(report.removed, 1);
    }

    #[test]
    fn edited_after_deletion_wins_over_the_tombstone() {
        // 删除发生在 2000，但另一台机器在 3000 又改过它，说明用户把任务捞回来了。
        let now = now_ms();
        let mut local = WorkbenchSnapshot::default();
        let mut revived = task("改回来", now - 1_000);
        revived.id = "t9".into();
        local.tasks.push(revived);
        let remote = WorkbenchSnapshot {
            tombstones: vec![tombstone(TombstoneKind::Task, "t9", now - 5_000)],
            ..Default::default()
        };

        let report = merge_snapshot(&mut local, remote);
        assert_eq!(local.tasks.len(), 1, "删除之后的编辑要保留");
        assert_eq!(report.removed, 0);
    }

    #[test]
    fn deleting_a_task_clears_its_order_and_tags() {
        let mut repo = crate::MemoryWorkbenchRepository::new();
        let task = repo.create_task("要删的", None);
        let mut snap = repo.export_snapshot();
        snap.today_order.push(task.id.clone());
        snap.task_tags.insert(task.id.clone(), vec!["tag-1".into()]);
        repo.import_snapshot(snap);

        repo.delete_task(&task.id);
        let snap = repo.export_snapshot();
        assert_eq!(snap.tasks.len(), 0);
        assert!(snap.today_order.is_empty());
        assert!(!snap.task_tags.contains_key(&task.id));
        assert_eq!(snap.tombstones.len(), 1);
        assert_eq!(snap.tombstones[0].kind, TombstoneKind::Task);
    }

    #[test]
    fn tombstone_round_trips_through_import_export() {
        let mut repo = crate::MemoryWorkbenchRepository::new();
        let note = repo.create_note("草稿", "");
        repo.delete_note(&note.id);
        let snap = repo.export_snapshot();
        assert_eq!(snap.tombstones.len(), 1);

        let mut other = crate::MemoryWorkbenchRepository::new();
        other.import_snapshot(snap.clone());
        assert_eq!(other.export_snapshot().tombstones, snap.tombstones);
    }

    #[test]
    fn newer_remote_task_wins_but_work_time_accumulates() {
        let mut local = WorkbenchSnapshot::default();
        let mut mine = task("写周报", 1000);
        mine.time_spent = 3_600_000;
        mine.time_spent_on_day
            .insert("2026-12-11".into(), 1_800_000);
        local.tasks.push(mine.clone());

        let mut theirs = mine.clone();
        theirs.title = "写周报（改）".into();
        theirs.updated_at = 2000;
        theirs.time_spent = 5_400_000;
        theirs
            .time_spent_on_day
            .insert("2026-12-11".into(), 900_000);
        theirs
            .time_spent_on_day
            .insert("2026-12-12".into(), 600_000);
        let remote = WorkbenchSnapshot {
            tasks: vec![theirs],
            ..Default::default()
        };

        let report = merge_snapshot(&mut local, remote);
        assert_eq!(report.updated, 1);
        assert!(report.is_clean());
        let merged = &local.tasks[0];
        assert_eq!(merged.title, "写周报（改）");
        // 用时取大，不是跟着胜者走：另一台机器的半小时不能丢。
        assert_eq!(merged.time_spent, 5_400_000);
        assert_eq!(merged.time_spent_on_day["2026-12-11"], 1_800_000);
        assert_eq!(merged.time_spent_on_day["2026-12-12"], 600_000);
    }

    #[test]
    fn same_version_different_content_is_a_conflict_and_keeps_local() {
        let mut local = WorkbenchSnapshot::default();
        local.tasks.push(task("本地版", 1000));
        let mut remote_task = task("远端版", 1000);
        remote_task.id = local.tasks[0].id.clone();
        let remote = WorkbenchSnapshot {
            tasks: vec![remote_task],
            ..Default::default()
        };

        let report = merge_snapshot(&mut local, remote);
        assert_eq!(report.kept_local, 1);
        assert_eq!(report.conflicts.len(), 1);
        assert!(report.conflicts[0].starts_with("task:"));
        assert_eq!(local.tasks[0].title, "本地版");
    }

    #[test]
    fn completion_log_unions_by_time() {
        let mut local = WorkbenchSnapshot::default();
        let mut mine = task("值日", 1000);
        mine.completion_log = vec![
            TaskCompletion {
                done_at: 100,
                day: "2026-12-10".into(),
                time_spent: 0,
            },
            TaskCompletion {
                done_at: 200,
                day: "2026-12-11".into(),
                time_spent: 0,
            },
        ];
        local.tasks.push(mine.clone());

        let mut theirs = mine.clone();
        theirs.updated_at = 2000;
        theirs.completion_log = vec![
            TaskCompletion {
                done_at: 200,
                day: "2026-12-11".into(),
                time_spent: 0,
            },
            TaskCompletion {
                done_at: 300,
                day: "2026-12-12".into(),
                time_spent: 0,
            },
        ];
        let report = merge_snapshot(
            &mut local,
            WorkbenchSnapshot {
                tasks: vec![theirs],
                ..Default::default()
            },
        );
        assert!(report.is_clean());
        let done: Vec<i64> = local.tasks[0]
            .completion_log
            .iter()
            .map(|c| c.done_at)
            .collect();
        assert_eq!(done, vec![100, 200, 300]);
    }

    #[test]
    fn orders_union_with_local_first() {
        let mut local = WorkbenchSnapshot {
            today_order: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        local.board_order.insert("today".into(), vec!["x".into()]);
        let remote = WorkbenchSnapshot {
            today_order: vec!["b".into(), "c".into()],
            board_order: HashMap::from([("today".to_string(), vec!["y".to_string()])]),
            ..Default::default()
        };
        merge_snapshot(&mut local, remote);
        assert_eq!(local.today_order, vec!["a", "b", "c"]);
        assert_eq!(local.board_order["today"], vec!["x", "y"]);
    }

    #[test]
    fn untimed_entities_union_and_report_conflicts() {
        let mut local = WorkbenchSnapshot::default();
        local.tags.push(wb_domain::Tag {
            id: "t1".into(),
            title: "工作".into(),
            color: None,
        });
        let remote = WorkbenchSnapshot {
            tags: vec![
                wb_domain::Tag {
                    id: "t1".into(),
                    title: "工作".into(),
                    color: None,
                },
                wb_domain::Tag {
                    id: "t2".into(),
                    title: "生活".into(),
                    color: None,
                },
            ],
            ..Default::default()
        };
        let report = merge_snapshot(&mut local, remote);
        assert_eq!(report.added, 1);
        assert_eq!(report.kept_local, 1);
        assert!(report.is_clean());
        assert_eq!(local.tags.len(), 2);

        // 同 id 不同颜色：没有时间戳可判胜负，记冲突、保留本地。
        let mut other = WorkbenchSnapshot::default();
        other.tags.push(wb_domain::Tag {
            id: "t1".into(),
            title: "工作".into(),
            color: Some("#ff0000".into()),
        });
        let report = merge_snapshot(&mut local, other);
        assert_eq!(report.conflicts, vec!["tag:t1".to_string()]);
        assert!(
            local
                .tags
                .iter()
                .find(|t| t.id == "t1")
                .unwrap()
                .color
                .is_none()
        );
    }

    #[test]
    fn notifications_merge_and_stay_capped() {
        let mut local = WorkbenchSnapshot::default();
        for i in 0..300 {
            local.notifications.push(wb_domain::AppNotification {
                id: format!("n{i}"),
                kind: wb_domain::NotificationKind::System,
                title: format!("本地 {i}"),
                body: String::new(),
                ref_type: None,
                ref_id: None,
                fire_at: i,
                status: wb_domain::NotificationStatus::Delivered,
                snooze_until: None,
                created_at: i,
                updated_at: i,
            });
        }
        let mut remote = Vec::new();
        for i in 300..800 {
            remote.push(wb_domain::AppNotification {
                id: format!("n{i}"),
                kind: wb_domain::NotificationKind::System,
                title: format!("远端 {i}"),
                body: String::new(),
                ref_type: None,
                ref_id: None,
                fire_at: i,
                status: wb_domain::NotificationStatus::Delivered,
                snooze_until: None,
                created_at: i,
                updated_at: i + 1,
            });
        }
        let report = merge_snapshot(
            &mut local,
            WorkbenchSnapshot {
                notifications: remote,
                ..Default::default()
            },
        );
        assert!(report.added >= 400);
        assert_eq!(local.notifications.len(), 500);
        // 上限裁掉的是最旧的：本地 0..299 全被裁，留下 300..799。
        assert_eq!(local.notifications[0].created_at, 300);
        let _ = now_ms();
    }
}
