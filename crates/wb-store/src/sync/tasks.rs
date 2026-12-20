//! 任务字段合并。

use super::MergeReport;
use crate::snapshot::WorkbenchSnapshot;
use std::collections::{HashMap, HashSet};
use wb_domain::{Task, TaskCompletion};

/// 任务合并：胜者决定计划/标题等字段，用时与完成日志按「两边取大/取并」。
pub(super) fn merge_tasks(
    local: &mut WorkbenchSnapshot,
    remote: Vec<Task>,
    report: &mut MergeReport,
) {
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

/// 判断一个完成任务是否可以和另一个合并（测试与调用方做断言用）。
pub fn same_completion(a: &TaskCompletion, b: &TaskCompletion) -> bool {
    a.done_at == b.done_at
}
