//! 任务读写、归档与排序。

use super::*;

impl MemoryWorkbenchRepository {
    pub fn tasks(&self) -> impl Iterator<Item = &Task> {
        self.tasks.values()
    }

    pub fn list_tasks(&self) -> Vec<Task> {
        let mut v: Vec<_> = self.tasks.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    pub fn get_task(&self, id: &str) -> Option<&Task> {
        self.tasks.get(id)
    }

    pub fn upsert_task(&mut self, mut task: Task) {
        normalize_task_schedule(&mut task);
        self.tasks.insert(task.id.clone(), task);
        self.touch();
    }

    pub fn create_task(&mut self, title: &str, project_id: Option<&str>) -> Task {
        let task = create_task_draft(title, project_id, None, now_ms());
        self.upsert_task(task.clone());
        task
    }

    pub fn complete_task(&mut self, id: &str) -> Option<Task> {
        let now = now_ms();
        let task = self.tasks.get_mut(id)?;
        if try_advance_repeat(task, now) {
            let out = task.clone();
            self.touch();
            return Some(out);
        }
        mark_task_complete(task, now);
        let out = task.clone();
        self.touch();
        Some(out)
    }

    pub fn incomplete_task(&mut self, id: &str) -> Option<Task> {
        let now = now_ms();
        let task = self.tasks.get_mut(id)?;
        mark_task_incomplete(task, now);
        let out = task.clone();
        self.touch();
        Some(out)
    }

    /// 完成时间早于 `cutoff_ms` 且整棵子树都达到同一条件的任务（`done_on` 缺省用
    /// `updated_at`），按创建时间排序。供设置页「归档旧完成任务」使用：
    /// 只要有一个未达标的子任务就不收父任务，免得级联删除带走完好的子任务。
    pub fn archivable_done_tasks(&self, cutoff_ms: i64) -> Vec<Task> {
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for task in self.tasks.values() {
            if let Some(parent) = task.parent_id.as_deref() {
                children.entry(parent).or_default().push(task.id.as_str());
            }
        }
        let mut memo: HashMap<String, bool> = HashMap::new();
        let mut out: Vec<Task> = self
            .tasks
            .values()
            .filter(|task| {
                archivable(
                    &self.tasks,
                    &children,
                    task.id.as_str(),
                    cutoff_ms,
                    &mut memo,
                )
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    pub fn delete_task(&mut self, id: &str) {
        if self.tasks.remove(id).is_some() {
            self.record_tombstone(TombstoneKind::Task, id);
        } else {
            // 子任务在级联里也会走到这里；没删到就不必留墓碑。
            return;
        }
        self.task_tags.remove(id);
        self.today_order.retain(|x| x != id);
        for lane in self.board_order.values_mut() {
            lane.retain(|x| x != id);
        }
        // cascade children
        let children: Vec<_> = self
            .tasks
            .values()
            .filter(|t| t.parent_id.as_deref() == Some(id))
            .map(|t| t.id.clone())
            .collect();
        for cid in children {
            self.delete_task(&cid);
        }
        self.touch();
    }

    pub fn today_order(&self) -> &[String] {
        &self.today_order
    }

    /// 拖拽后的今日顺序整体落盘（顺序就是传进来的 id 序列）。
    pub fn set_today_order(&mut self, ids: Vec<String>) {
        if self.today_order == ids {
            return;
        }
        self.today_order = ids;
        self.touch();
    }

    /// 某一列（`active` / `backlog` / `done`）的手动顺序，没拖过就是空。
    pub fn board_order(&self, lane: &str) -> &[String] {
        self.board_order.get(lane).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn set_board_order(&mut self, lane: &str, ids: Vec<String>) {
        if self.board_order(lane) == ids.as_slice() {
            return;
        }
        self.board_order.insert(lane.to_string(), ids);
        self.touch();
    }
}
