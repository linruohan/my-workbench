//! 标签读写与任务标签关系。

use super::*;

impl MemoryWorkbenchRepository {
    pub fn get_tag(&self, id: &str) -> Option<&Tag> {
        self.tags.get(id)
    }

    /// Count only: the tags page header needs a number, not a cloned list.
    pub fn tag_count(&self) -> usize {
        self.tags.len()
    }

    pub fn list_tags(&self) -> Vec<Tag> {
        let mut v: Vec<_> = self.tags.values().cloned().collect();
        v.sort_by_key(|a| a.title.clone());
        v
    }

    pub fn create_tag(&mut self, title: &str) -> Tag {
        let title = title.trim();
        if let Some(existing) = self.tags.values().find(|t| t.title == title) {
            return existing.clone();
        }
        let now = now_ms();
        let tag = Tag {
            id: create_id(now),
            title: title.to_string(),
            color: None,
        };
        self.tags.insert(tag.id.clone(), tag.clone());
        self.touch();
        tag
    }

    pub fn tags_for_task(&self, task_id: &str) -> Vec<Tag> {
        let Some(ids) = self.task_tags.get(task_id) else {
            return Vec::new();
        };
        let mut v: Vec<_> = ids
            .iter()
            .filter_map(|id| self.tags.get(id).cloned())
            .collect();
        v.sort_by_key(|a| a.title.clone());
        v
    }

    pub fn add_tag_to_task(&mut self, task_id: &str, tag_id: &str) {
        self.task_tags
            .entry(task_id.to_string())
            .or_default()
            .insert(tag_id.to_string());
        self.touch();
    }

    pub fn remove_tag_from_task(&mut self, task_id: &str, tag_id: &str) {
        if let Some(set) = self.task_tags.get_mut(task_id) {
            set.remove(tag_id);
            self.touch();
        }
    }

    /// Root-level incomplete tasks that carry `tag_id` (or all tagged roots if looking up counts).
    pub fn task_has_tag(&self, task_id: &str, tag_id: &str) -> bool {
        self.task_tags
            .get(task_id)
            .map(|set| set.contains(tag_id))
            .unwrap_or(false)
    }

    pub fn count_tasks_for_tag(&self, tag_id: &str) -> usize {
        self.task_tags
            .values()
            .filter(|set| set.contains(tag_id))
            .count()
    }

    pub fn rename_tag(&mut self, id: &str, title: &str) -> bool {
        let title = title.trim();
        if title.is_empty() || !self.tags.contains_key(id) {
            return false;
        }
        if self
            .tags
            .values()
            .any(|tag| tag.id != id && tag.title == title)
        {
            return false;
        }
        if let Some(tag) = self.tags.get_mut(id) {
            tag.title = title.to_string();
            self.touch();
            return true;
        }
        false
    }

    pub fn delete_tag(&mut self, id: &str) -> bool {
        if self.tags.remove(id).is_none() {
            return false;
        }
        for tags in self.task_tags.values_mut() {
            tags.remove(id);
        }
        self.record_tombstone(TombstoneKind::Tag, id);
        self.touch();
        true
    }
}
