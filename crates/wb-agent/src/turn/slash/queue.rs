//! 用户消息排队。

use super::super::*;

pub(in crate::turn) fn parse_queue(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default()
}

pub fn queued_user_texts(thread: &AgentThread) -> Vec<String> {
    parse_queue(thread.queue_json.as_deref())
}

pub fn enqueue_user_text(
    repo: &mut MemoryWorkbenchRepository,
    thread_id: &str,
    text: &str,
) -> usize {
    let Some(mut thread) = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == thread_id)
    else {
        return 0;
    };
    let mut queue = parse_queue(thread.queue_json.as_deref());
    queue.push(text.to_string());
    let n = queue.len();
    thread.queue_json = Some(serde_json::to_string(&queue).unwrap_or_else(|_| "[]".into()));
    thread.updated_at = now_ms();
    repo.upsert_agent_thread(thread);
    n
}

/// Drop one queued entry by index. Returns the remaining queue length.
pub fn remove_queued_user_text(
    repo: &mut MemoryWorkbenchRepository,
    thread_id: &str,
    index: usize,
) -> usize {
    let Some(mut thread) = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == thread_id)
    else {
        return 0;
    };
    let mut queue = parse_queue(thread.queue_json.as_deref());
    if index >= queue.len() {
        return queue.len();
    }
    queue.remove(index);
    let n = queue.len();
    thread.queue_json = if queue.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&queue).unwrap_or_else(|_| "[]".into()))
    };
    thread.updated_at = now_ms();
    repo.upsert_agent_thread(thread);
    n
}

/// Replace one queued entry, e.g. after the user edited it.
pub fn update_queued_user_text(
    repo: &mut MemoryWorkbenchRepository,
    thread_id: &str,
    index: usize,
    text: &str,
) -> bool {
    let Some(mut thread) = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == thread_id)
    else {
        return false;
    };
    let mut queue = parse_queue(thread.queue_json.as_deref());
    let Some(slot) = queue.get_mut(index) else {
        return false;
    };
    *slot = text.to_string();
    thread.queue_json = Some(serde_json::to_string(&queue).unwrap_or_else(|_| "[]".into()));
    thread.updated_at = now_ms();
    repo.upsert_agent_thread(thread);
    true
}

pub fn dequeue_user_text(repo: &mut MemoryWorkbenchRepository, thread_id: &str) -> Option<String> {
    let mut thread = repo
        .list_agent_threads()
        .into_iter()
        .find(|t| t.id == thread_id)?;
    let mut queue = parse_queue(thread.queue_json.as_deref());
    if queue.is_empty() {
        return None;
    }
    let next = queue.remove(0);
    thread.queue_json = if queue.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&queue).unwrap_or_else(|_| "[]".into()))
    };
    thread.updated_at = now_ms();
    repo.upsert_agent_thread(thread);
    Some(next)
}
