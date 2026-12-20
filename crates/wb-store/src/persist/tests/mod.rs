use super::*;

pub(super) fn snapshot_json(snap: &WorkbenchSnapshot) -> String {
    serde_json::to_string_pretty(snap).unwrap()
}

pub(super) fn test_msg(id: &str, thread_id: &str, content: &str, created_at: i64) -> AgentMessage {
    AgentMessage {
        id: id.into(),
        thread_id: thread_id.into(),
        role: wb_domain::AgentRole::User,
        content: content.into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        created_at,
        duration_ms: None,
    }
}

mod backup;
mod messages;
mod prefs;
mod store;
