//! 旧 Agent 会话分片读写。

use super::*;

/// Transcript payload of the legacy single `agent_messages.json` (and of the
/// daily backup files, which keep the same combined format).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::persist) struct AgentMessagesFile {
    #[serde(default)]
    pub(in crate::persist) messages: Vec<AgentMessage>,
}

/// One thread's transcript shard: `agent_messages/<thread>.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::persist) struct AgentMessagesShard {
    #[serde(default)]
    pub(in crate::persist) thread_id: String,
    #[serde(default)]
    pub(in crate::persist) messages: Vec<AgentMessage>,
}

/// Borrowed shard payload for writing without cloning the message list.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentMessagesShardRef<'a> {
    thread_id: &'a str,
    messages: &'a [AgentMessage],
}

mod load;
mod write;

pub(in crate::persist) use load::{load_agent_messages, shard_file_name};
pub(in crate::persist) use write::write_transcripts;
