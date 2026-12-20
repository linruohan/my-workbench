use super::*;
use wb_domain::{Task, Tombstone, TombstoneKind, create_task_draft};

mod merge;
mod tombstone;

pub(super) fn task(title: &str, updated_at: i64) -> Task {
    let mut task = create_task_draft(title, None, None, Some(updated_at));
    task.updated_at = updated_at;
    task
}

pub(super) fn tombstone(kind: TombstoneKind, id: &str, deleted_at: i64) -> Tombstone {
    Tombstone {
        kind,
        id: id.to_string(),
        deleted_at,
    }
}
