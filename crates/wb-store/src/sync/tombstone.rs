//! 墓碑合并与按删除时间剔除。

use crate::snapshot::WorkbenchSnapshot;
use std::collections::{HashMap, HashSet};
use wb_domain::{Tombstone, TombstoneKind};

/// 两边墓碑取并集：同一条删除保留最晚的时间；顺手清理过期条目。
pub(super) fn merge_tombstones(
    local: &[Tombstone],
    remote: &[Tombstone],
    now: i64,
) -> Vec<Tombstone> {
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

pub(super) fn tombstone_index(tombstones: &[Tombstone]) -> HashMap<(TombstoneKind, String), i64> {
    tombstones
        .iter()
        .map(|t| ((t.kind, t.id.clone()), t.deleted_at))
        .collect()
}

pub(super) fn is_dead(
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
pub(super) fn drop_dead(
    snap: &mut WorkbenchSnapshot,
    index: &HashMap<(TombstoneKind, String), i64>,
) -> usize {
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

pub(super) fn tombstoned_ids(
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
pub(super) fn drop_dead_remote(
    snap: &mut WorkbenchSnapshot,
    index: &HashMap<(TombstoneKind, String), i64>,
) {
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
pub(super) fn retain_dead<T>(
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
