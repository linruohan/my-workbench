//! 快照导入时的分桶与墓碑裁剪。

use super::{MAX_TOMBSTONES, MemoryWorkbenchRepository};
use std::collections::{HashMap, VecDeque};
use wb_domain::{AgentEvent, TimedRunRecord, Tombstone};

/// Group a snapshot's flat run list into the per-task buckets used at runtime.
pub(super) fn snapshot_timed_runs(
    runs: Vec<TimedRunRecord>,
) -> HashMap<String, VecDeque<TimedRunRecord>> {
    let mut map: HashMap<String, VecDeque<TimedRunRecord>> = HashMap::new();
    for run in runs {
        map.entry(run.task_id.clone()).or_default().push_back(run);
    }
    for bucket in map.values_mut() {
        while bucket.len() > 200 {
            bucket.pop_front();
        }
    }
    map
}

/// Group a snapshot's flat event list into the per-thread buckets used at runtime.
pub(super) fn snapshot_agent_events(
    events: Vec<AgentEvent>,
) -> HashMap<String, VecDeque<AgentEvent>> {
    let mut map: HashMap<String, VecDeque<AgentEvent>> = HashMap::new();
    for event in events {
        map.entry(event.thread_id.clone())
            .or_default()
            .push_back(event);
    }
    for bucket in map.values_mut() {
        while bucket.len() > MemoryWorkbenchRepository::AGENT_EVENT_CAP {
            bucket.pop_front();
        }
    }
    map
}

/// 墓碑保留期：再久以前的删除，另一台机器上的副本也不太可能还活着，
/// 留着只会让快照变大。
const TOMBSTONE_RETENTION_MS: i64 = 90 * 24 * 60 * 60 * 1000;
pub(crate) fn prune_tombstones_at(tombstones: Vec<Tombstone>, now: i64) -> Vec<Tombstone> {
    let mut tombstones = tombstones;
    prune_tombstones(&mut tombstones, now);
    tombstones
}

pub(super) fn prune_tombstones(tombstones: &mut Vec<Tombstone>, now: i64) {
    let cutoff = now - TOMBSTONE_RETENTION_MS;
    tombstones.retain(|t| t.deleted_at >= cutoff);
    if tombstones.len() > MAX_TOMBSTONES {
        tombstones.sort_by_key(|t| t.deleted_at);
        let excess = tombstones.len() - MAX_TOMBSTONES;
        tombstones.drain(..excess);
    }
}
