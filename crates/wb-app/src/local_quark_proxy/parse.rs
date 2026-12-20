//! 解析 LocalQuark 聊天响应并回写流。

use super::ToolCall;
use crate::host_bridge::args_object;
use serde_json::{Value, json};
use std::collections::HashMap;

pub(crate) struct ParsedChat {
    pub(crate) text: String,
    pub(crate) tool_calls: Vec<ToolCall>,
}

pub(crate) fn parse_chat_response(ollama: bool, body: &str) -> anyhow::Result<ParsedChat> {
    if ollama {
        parse_ollama_stream(body)
    } else {
        parse_openai_stream(body)
    }
}

pub(crate) fn parse_ollama_stream(body: &str) -> anyhow::Result<ParsedChat> {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for line in body.lines() {
        let Ok(chunk) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if let Some(content) = chunk.pointer("/message/content").and_then(Value::as_str) {
            text.push_str(content);
        }
        if let Some(calls) = chunk
            .pointer("/message/tool_calls")
            .and_then(Value::as_array)
        {
            for (index, call) in calls.iter().enumerate() {
                tool_calls.push(ToolCall {
                    id: call
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("ollama-{index}")),
                    name: call
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    arguments: call
                        .pointer("/function/arguments")
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                });
            }
        }
    }
    Ok(ParsedChat { text, tool_calls })
}

pub(crate) fn parse_openai_stream(body: &str) -> anyhow::Result<ParsedChat> {
    if !body.lines().any(|line| line.trim().starts_with("data:")) {
        return parse_openai_json(body);
    }
    let mut text = String::new();
    let mut partial: HashMap<usize, ToolCall> = HashMap::new();
    for line in body.lines() {
        let line = line.trim();
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            continue;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(content) = chunk
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
        {
            text.push_str(content);
        }
        if let Some(calls) = chunk
            .pointer("/choices/0/delta/tool_calls")
            .and_then(Value::as_array)
        {
            for call in calls {
                let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let entry = partial.entry(index).or_insert_with(|| ToolCall {
                    id: format!("call-{index}"),
                    name: String::new(),
                    arguments: json!(""),
                });
                if let Some(id) = call.get("id").and_then(Value::as_str) {
                    entry.id = id.to_string();
                }
                if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                    entry.name = name.to_string();
                }
                if let Some(fragment) = call.pointer("/function/arguments").and_then(Value::as_str)
                {
                    let current = entry.arguments.as_str().unwrap_or("").to_string();
                    entry.arguments = json!(format!("{current}{fragment}"));
                }
            }
        }
    }
    let mut tool_calls: Vec<_> = partial.into_iter().collect();
    tool_calls.sort_by_key(|(index, _)| *index);
    Ok(ParsedChat {
        text,
        tool_calls: tool_calls
            .into_iter()
            .map(|(_, mut call)| {
                call.arguments = args_object(&call.arguments);
                call
            })
            .collect(),
    })
}

pub(crate) fn parse_openai_json(body: &str) -> anyhow::Result<ParsedChat> {
    let value: Value = serde_json::from_str(body).unwrap_or_else(|_| json!({}));
    let message = value
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(json!({}));
    let text = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let mut tool_calls = Vec::new();
    if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
        for (index, call) in calls.iter().enumerate() {
            tool_calls.push(ToolCall {
                id: call
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("call-{index}")),
                name: call
                    .pointer("/function/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                arguments: args_object(call.pointer("/function/arguments").unwrap_or(&json!({}))),
            });
        }
    }
    Ok(ParsedChat { text, tool_calls })
}

pub(crate) fn rewrite_stream(ollama: bool, parsed: &ParsedChat, calls: &[ToolCall]) -> String {
    if ollama {
        let mut message = json!({
            "role": "assistant",
            "content": parsed.text
        });
        if !calls.is_empty() {
            message["tool_calls"] = json!(
                calls
                    .iter()
                    .map(|call| json!({
                        "id": call.id,
                        "function": { "name": call.name, "arguments": call.arguments }
                    }))
                    .collect::<Vec<_>>()
            );
        }
        format!(
            "{}\n{}\n",
            json!({ "message": message, "done": false }),
            json!({ "message": { "role": "assistant", "content": "" }, "done": true })
        )
    } else {
        let mut out = String::new();
        if !parsed.text.is_empty() {
            out.push_str(&format!(
                "data: {}\n\n",
                json!({ "choices": [{ "delta": { "content": parsed.text } }] })
            ));
        }
        if !calls.is_empty() {
            let deltas: Vec<Value> = calls
                .iter()
                .enumerate()
                .map(|(index, call)| {
                    json!({
                        "index": index,
                        "id": call.id,
                        "function": {
                            "name": call.name,
                            "arguments": call.arguments.to_string()
                        }
                    })
                })
                .collect();
            out.push_str(&format!(
                "data: {}\n\n",
                json!({ "choices": [{ "delta": { "tool_calls": deltas } }] })
            ));
        }
        out.push_str("data: [DONE]\n\n");
        out
    }
}
