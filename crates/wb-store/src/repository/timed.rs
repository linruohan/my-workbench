//! 定时任务与运行记录。

use super::*;

impl MemoryWorkbenchRepository {
    pub fn list_timed_tasks(&self) -> Vec<TimedTask> {
        let mut v: Vec<_> = self.timed_tasks.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    pub fn upsert_timed_task(&mut self, task: TimedTask) {
        self.timed_tasks.insert(task.id.clone(), task);
        self.touch();
    }

    pub fn delete_timed_task(&mut self, id: &str) {
        if self.timed_tasks.remove(id).is_some() {
            self.record_tombstone(TombstoneKind::TimedTask, id);
        }
        self.timed_runs.remove(id);
        self.touch();
    }

    pub fn get_timed_task(&self, id: &str) -> Option<&TimedTask> {
        self.timed_tasks.get(id)
    }

    pub fn append_timed_run(&mut self, record: TimedRunRecord) {
        const CAP: usize = 200;
        let task_id = record.task_id.clone();
        let runs = self.timed_runs.entry(task_id).or_default();
        runs.push_back(record);
        while runs.len() > CAP {
            runs.pop_front();
        }
        self.touch();
    }

    pub fn list_timed_runs(&self, task_id: &str) -> Vec<TimedRunRecord> {
        let mut runs: Vec<_> = self
            .timed_runs
            .get(task_id)
            .map(|runs| runs.iter().cloned().collect())
            .unwrap_or_default();
        runs.sort_by_key(|run| std::cmp::Reverse(run.ran_at));
        runs
    }

    /// Stable order for snapshots so an untouched file does not churn.
    pub(in crate::repository) fn flatten_timed_runs(&self) -> Vec<TimedRunRecord> {
        let mut runs: Vec<_> = self.timed_runs.values().flatten().cloned().collect();
        runs.sort_by(|a, b| (a.ran_at, &a.id).cmp(&(b.ran_at, &b.id)));
        runs
    }
}
