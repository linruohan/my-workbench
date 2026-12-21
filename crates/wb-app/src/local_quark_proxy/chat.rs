//! LocalQuark 聊天请求的工具注入与宿主工具回合。

use super::http::{HttpRequest, forward_plain, http_response, request_path, request_url};
use super::parse::ParsedChat;
use super::parse::{parse_chat_response, rewrite_stream};
use super::{MAX_HOST_ROUNDS, PendingHostRound, ProxyState, ToolCall};
use crate::host_bridge::{
    args_object, dispatch_host_tool_enforcing_mode, host_tool_declarations, is_host_tool,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;

pub(super) async fn handle_chat(
    request: HttpRequest,
    state: &ProxyState,
) -> anyhow::Result<Vec<u8>> {
    let url = request_url(&request)?;
    let ollama = request_path(&request.target).ends_with("/api/chat")
        || request_path(&url).ends_with("/api/chat");
    let mut body: Value = serde_json::from_slice(&request.body).unwrap_or_else(|_| json!({}));
    if body.get("tools").and_then(Value::as_array).is_none() {
        return forward_plain(&state.client, &request).await;
    }
    inject_host_tools(&mut body);
    inject_pending_host_round(&mut body, &state.pending, ollama);
    let repo = state.repo.to_string_lossy().into_owned();
    for _ in 0..MAX_HOST_ROUNDS {
        let upstream = post_json(&state.client, &url, &request.headers, &body).await?;
        let parsed = parse_chat_response(ollama, &upstream)?;
        let (host_calls, forge_calls): (Vec<_>, Vec<_>) = parsed
            .tool_calls
            .iter()
            .cloned()
            .partition(|call| is_host_tool(&call.name));
        if host_calls.is_empty() {
            return Ok(http_response(
                200,
                content_type(ollama),
                rewrite_stream(ollama, &parsed, &parsed.tool_calls).as_bytes(),
            ));
        }
        let host_results = execute_host_calls(&repo, &host_calls);
        if forge_calls.is_empty() {
            append_tool_round(&mut body, &parsed, &host_calls, &host_results, ollama);
            continue;
        }
        remember_pending(&state.pending, &forge_calls, host_calls, host_results);
        return Ok(http_response(
            200,
            content_type(ollama),
            rewrite_stream(ollama, &parsed, &forge_calls).as_bytes(),
        ));
    }
    Ok(http_response(
        200,
        content_type(ollama),
        rewrite_stream(
            ollama,
            &ParsedChat {
                text: "工作台工具连续调用过多，已停止。".into(),
                tool_calls: Vec::new(),
            },
            &[],
        )
        .as_bytes(),
    ))
}

pub(crate) fn inject_host_tools(body: &mut Value) {
    let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) else {
        return;
    };
    let existing: Vec<String> = tools
        .iter()
        .filter_map(|tool| {
            tool.pointer("/function/name")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    for declaration in host_tool_declarations() {
        let name = declaration
            .pointer("/function/name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !existing.iter().any(|item| item == name) {
            tools.push(declaration);
        }
    }
}

pub(crate) fn inject_pending_host_round(
    body: &mut Value,
    pending: &Mutex<HashMap<String, PendingHostRound>>,
    ollama: bool,
) {
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    let forge_ids: Vec<String> = messages
        .iter()
        .filter(|message| message.get("role").and_then(Value::as_str) == Some("tool"))
        .filter_map(|message| {
            message
                .get("tool_call_id")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let mut pending = pending.lock().unwrap_or_else(|err| err.into_inner());
    let Some(id) = forge_ids
        .iter()
        .find(|id| pending.contains_key(*id))
        .cloned()
    else {
        return;
    };
    let Some(round) = pending.remove(&id) else {
        return;
    };
    for forge_id in &forge_ids {
        pending.remove(forge_id);
    }
    if let Some(assistant) = messages.iter_mut().rev().find(|message| {
        message.get("role").and_then(Value::as_str) == Some("assistant")
            && message.get("tool_calls").is_some()
    }) {
        if let Some(calls) = assistant
            .get_mut("tool_calls")
            .and_then(Value::as_array_mut)
        {
            for call in &round.host_calls {
                calls.push(echoed_tool_call(call, ollama));
            }
        }
    }
    for (call_id, content) in round.host_results {
        messages.push(json!({
            "role": "tool",
            "tool_call_id": call_id,
            "content": content
        }));
    }
}

pub(crate) fn remember_pending(
    pending: &Mutex<HashMap<String, PendingHostRound>>,
    forge_calls: &[ToolCall],
    host_calls: Vec<ToolCall>,
    host_results: Vec<(String, String)>,
) {
    let round = PendingHostRound {
        host_calls,
        host_results,
    };
    let mut pending = pending.lock().unwrap_or_else(|err| err.into_inner());
    for call in forge_calls {
        pending.insert(call.id.clone(), round.clone());
    }
}

pub(crate) fn execute_host_calls(repo: &str, calls: &[ToolCall]) -> Vec<(String, String)> {
    calls
        .iter()
        .map(|call| {
            let args = args_object(&call.arguments);
            let text = match dispatch_host_tool_enforcing_mode(repo, &call.name, &args) {
                Ok(text) | Err(text) => text,
            };
            (call.id.clone(), text)
        })
        .collect()
}

pub(crate) fn append_tool_round(
    body: &mut Value,
    parsed: &ParsedChat,
    calls: &[ToolCall],
    results: &[(String, String)],
    ollama: bool,
) {
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    messages.push(assistant_message(parsed, calls, ollama));
    for (call_id, content) in results {
        messages.push(json!({
            "role": "tool",
            "tool_call_id": call_id,
            "content": content
        }));
    }
}

pub(crate) fn assistant_message(parsed: &ParsedChat, calls: &[ToolCall], ollama: bool) -> Value {
    json!({
        "role": "assistant",
        "content": parsed.text,
        "tool_calls": calls.iter().map(|call| echoed_tool_call(call, ollama)).collect::<Vec<_>>()
    })
}

pub(crate) fn echoed_tool_call(call: &ToolCall, ollama: bool) -> Value {
    let arguments = if ollama {
        args_object(&call.arguments)
    } else {
        json!(call.arguments.to_string())
    };
    json!({
        "id": call.id,
        "type": "function",
        "function": {
            "name": call.name,
            "arguments": arguments
        }
    })
}

pub(crate) fn content_type(ollama: bool) -> &'static str {
    if ollama {
        "application/x-ndjson"
    } else {
        "text/event-stream"
    }
}

pub(crate) async fn post_json(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
    body: &Value,
) -> anyhow::Result<String> {
    let mut req = client.post(url).json(body);
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("authorization")
            || name.eq_ignore_ascii_case("content-type")
            || name.to_ascii_lowercase().starts_with("x-")
        {
            req = req.header(name, value);
        }
    }
    let resp = req.send().await?;
    let status = resp.status();
    let text = resp.text().await?;
    if !status.is_success() {
        anyhow::bail!("上游返回 {status}: {text}");
    }
    Ok(text)
}
