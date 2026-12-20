//! 旧 Agent 消息、正文索引、事件与审批。

use super::*;

impl MemoryWorkbenchRepository {
    pub fn list_agent_messages(&self) -> Vec<AgentMessage> {
        let mut v: Vec<_> = self.agent_messages.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    /// 取得当前正文索引；serial 变化时按 `messages_by_thread` 的插入顺序重建。
    /// 返回 `Ref` 让 matching 与 excerpt 共用同一次构建。
    fn body_index(&self) -> std::cell::Ref<'_, AgentBodyIndex> {
        // 先把 serial 读成标量：if 条件里的临时 `Ref` 会活到整个 if 结束，
        // 那样 block 里的 `borrow_mut()` 会因重复借用而 panic。
        let cached_serial = self.body_index.borrow().serial;
        if cached_serial != Some(self.agent_messages_serial) {
            let mut entries = Vec::new();
            let mut by_thread = HashMap::new();
            for (thread_id, ids) in &self.messages_by_thread {
                let mut slots = Vec::with_capacity(ids.len());
                for id in ids {
                    let Some(message) = self.agent_messages.get(id) else {
                        continue;
                    };
                    if message.content.is_empty() {
                        continue;
                    }
                    slots.push(entries.len());
                    entries.push(AgentBodyEntry {
                        thread_id: thread_id.clone(),
                        lower: message.content.to_lowercase(),
                        body: message.content.replace('\n', " "),
                    });
                }
                if !slots.is_empty() {
                    by_thread.insert(thread_id.clone(), slots);
                }
            }
            *self.body_index.borrow_mut() = AgentBodyIndex {
                serial: Some(self.agent_messages_serial),
                entries,
                by_thread,
            };
        }
        self.body_index.borrow()
    }

    /// Threads whose message bodies contain `query`.
    ///
    /// 走小写正文索引：查询只做 `contains`，不再为每条消息现算 `to_lowercase()`。
    /// Matching ignores case, so callers may pass the raw query.
    pub fn agent_thread_ids_matching(&self, query: &str) -> std::collections::HashSet<String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return std::collections::HashSet::new();
        }
        let index = self.body_index();
        index
            .entries
            .iter()
            .filter(|entry| entry.lower.contains(&needle))
            .map(|entry| entry.thread_id.clone())
            .collect()
    }

    /// A short excerpt around `query` in `thread_id`'s first matching message.
    pub fn agent_message_excerpt(&self, thread_id: &str, query: &str) -> Option<String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let index = self.body_index();
        let entry = index.by_thread.get(thread_id)?.iter().find_map(|&i| {
            let entry = &index.entries[i];
            entry.lower.contains(&needle).then_some(entry)
        })?;
        // `body` 只把 '\n' 换成空格（同为 1 char / 1 byte），字节偏移与 lower 一致。
        let at = entry.lower.find(&needle).unwrap_or(0);
        let start = at.saturating_sub(12);
        let text: String = entry.body.chars().skip(start).take(48).collect();
        Some(format!("…{text}"))
    }

    pub(in crate::repository) fn rebuild_message_index(&mut self) {
        self.messages_by_thread.clear();
        for message in self.agent_messages.values() {
            self.messages_by_thread
                .entry(message.thread_id.clone())
                .or_default()
                .push(message.id.clone());
        }
    }

    pub fn messages_for_thread(&self, thread_id: &str) -> Vec<AgentMessage> {
        let Some(ids) = self.messages_by_thread.get(thread_id) else {
            return Vec::new();
        };
        let mut v = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(message) = self.agent_messages.get(id) {
                v.push(message.clone());
            }
        }
        v.sort_by_key(|message| message.created_at);
        v
    }

    pub fn upsert_agent_message(&mut self, msg: AgentMessage) {
        let mut moved_from: Option<String> = None;
        if let Some(previous) = self.agent_messages.get(&msg.id)
            && previous.thread_id != msg.thread_id
        {
            let previous_thread = previous.thread_id.clone();
            if let Some(bucket) = self.messages_by_thread.get_mut(&previous_thread) {
                bucket.retain(|id| id != &msg.id);
            }
            moved_from = Some(previous_thread);
        }
        let thread_id = msg.thread_id.clone();
        let bucket = self
            .messages_by_thread
            .entry(thread_id.clone())
            .or_default();
        if !bucket.iter().any(|id| id == &msg.id) {
            bucket.push(msg.id.clone());
        }
        self.agent_messages.insert(msg.id.clone(), msg);
        self.touch_agent_messages_for(&thread_id);
        if let Some(previous_thread) = moved_from {
            self.touch_agent_messages_for(&previous_thread);
        }
    }

    pub fn clear_agent_messages(&mut self, thread_id: &str) {
        self.agent_messages.retain(|_, m| m.thread_id != thread_id);
        self.messages_by_thread.remove(thread_id);
        self.agent_approvals.retain(|_, a| a.thread_id != thread_id);
        self.agent_events.remove(thread_id);
        if let Some(thread) = self.agent_threads.get_mut(thread_id) {
            thread.queue_json = None;
            thread.updated_at = now_ms();
        }
        self.touch_agent_messages_for(thread_id);
    }

    /// Insert `summary` and drop the messages whose ids are listed in `replaced`.
    pub fn compact_agent_history(
        &mut self,
        thread_id: &str,
        summary: AgentMessage,
        replaced: &[String],
    ) {
        if replaced.is_empty() {
            return;
        }
        self.agent_messages
            .retain(|id, _| !replaced.iter().any(|r| r == id));
        self.agent_approvals
            .retain(|_, a| a.thread_id != thread_id || a.created_at >= summary.created_at);
        self.agent_messages
            .insert(summary.id.clone(), summary.clone());
        self.rebuild_message_index();
        if let Some(thread) = self.agent_threads.get_mut(thread_id) {
            thread.updated_at = now_ms();
        }
        self.touch_agent_messages_for(thread_id);
    }

    /// Drop messages in `thread_id` created at or after `created_at` (inclusive).
    pub fn truncate_agent_messages_at(&mut self, thread_id: &str, created_at: i64) {
        self.agent_messages
            .retain(|_, m| m.thread_id != thread_id || m.created_at < created_at);
        self.rebuild_message_index();
        self.agent_approvals
            .retain(|_, a| a.thread_id != thread_id || a.created_at < created_at);
        if let Some(events) = self.agent_events.get_mut(thread_id) {
            events.retain(|event| event.created_at < created_at);
        }
        if let Some(thread) = self.agent_threads.get_mut(thread_id) {
            thread.updated_at = now_ms();
        }
        self.touch_agent_messages_for(thread_id);
    }

    /// 清理早于 `before_ms` 的会话正文（保留最近的对话上下文）；
    /// 返回删掉的条数。线程本身、审批与事件账本不动。
    pub fn prune_agent_messages_before(&mut self, before_ms: i64) -> usize {
        let affected: HashSet<String> = self
            .agent_messages
            .values()
            .filter(|m| m.created_at < before_ms)
            .map(|m| m.thread_id.clone())
            .collect();
        if affected.is_empty() {
            return 0;
        }
        let before = self.agent_messages.len();
        self.agent_messages.retain(|_, m| m.created_at >= before_ms);
        self.rebuild_message_index();
        for thread_id in affected {
            self.dirty_message_threads.insert(thread_id);
        }
        self.touch_agent_messages();
        before - self.agent_messages.len()
    }

    pub(in crate::repository) const AGENT_EVENT_CAP: usize = 400;

    /// Append a session ledger line and keep the newest 400 events for that thread.
    pub fn append_agent_event(&mut self, event: AgentEvent) {
        let events = self
            .agent_events
            .entry(event.thread_id.clone())
            .or_default();
        events.push_back(event);
        while events.len() > Self::AGENT_EVENT_CAP {
            events.pop_front();
        }
        self.touch();
    }

    pub fn agent_events_for_thread(&self, thread_id: &str) -> Vec<AgentEvent> {
        self.agent_events
            .get(thread_id)
            .map(|events| events.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Stable order for snapshots so an untouched file does not churn.
    pub(in crate::repository) fn flatten_agent_events(&self) -> Vec<AgentEvent> {
        let mut events: Vec<_> = self.agent_events.values().flatten().cloned().collect();
        events.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        events
    }

    pub fn list_agent_approvals(&self) -> Vec<AgentApproval> {
        let mut v: Vec<_> = self.agent_approvals.values().cloned().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        v
    }

    pub fn upsert_agent_approval(&mut self, a: AgentApproval) {
        self.agent_approvals.insert(a.id.clone(), a);
        self.touch();
    }
}
