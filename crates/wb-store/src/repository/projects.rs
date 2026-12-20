//! 项目读写、归档与删除。

use super::*;

impl MemoryWorkbenchRepository {
    pub fn get_project(&self, id: &str) -> Option<&Project> {
        self.projects.get(id)
    }

    pub fn list_projects(&self) -> Vec<Project> {
        let mut v: Vec<_> = self.projects.values().cloned().collect();
        v.sort_by(|a, b| {
            if a.id == INBOX_PROJECT_ID {
                return std::cmp::Ordering::Less;
            }
            if b.id == INBOX_PROJECT_ID {
                return std::cmp::Ordering::Greater;
            }
            a.created_at.cmp(&b.created_at)
        });
        v
    }

    pub fn create_project(&mut self, title: &str) -> Project {
        let now = now_ms();
        let p = Project {
            id: create_id(now),
            title: title.trim().to_string(),
            is_archived: false,
            is_done: false,
            done_on: None,
            created_at: now,
            updated_at: now,
        };
        self.projects.insert(p.id.clone(), p.clone());
        self.buckets.insert(p.id.clone(), ProjectBucket::Active);
        self.touch();
        p
    }

    pub fn rename_project(&mut self, id: &str, title: &str) -> Option<Project> {
        {
            let p = self.projects.get_mut(id)?;
            p.title = title.trim().to_string();
            p.updated_at = now_ms();
        }
        self.touch();
        self.projects.get(id).cloned()
    }

    pub fn set_project_archived(&mut self, id: &str, archived: bool) -> Option<Project> {
        if id == INBOX_PROJECT_ID {
            return None;
        }
        {
            let p = self.projects.get_mut(id)?;
            p.is_archived = archived;
            p.updated_at = now_ms();
        }
        self.buckets.insert(
            id.to_string(),
            if archived {
                ProjectBucket::Backlog
            } else {
                ProjectBucket::Active
            },
        );
        self.touch();
        self.projects.get(id).cloned()
    }

    /// Removes a project and every task that belongs to it. The inbox cannot be deleted.
    pub fn delete_project(&mut self, id: &str) -> bool {
        if id == INBOX_PROJECT_ID || !self.projects.contains_key(id) {
            return false;
        }
        self.projects.remove(id);
        self.buckets.remove(id);
        self.record_tombstone(TombstoneKind::Project, id);
        let task_ids: Vec<String> = self
            .tasks
            .values()
            .filter(|task| task.project_id == id)
            .map(|task| task.id.clone())
            .collect();
        for task_id in task_ids {
            if self.tasks.contains_key(&task_id) {
                self.delete_task(&task_id);
            }
        }
        self.touch();
        true
    }
}
