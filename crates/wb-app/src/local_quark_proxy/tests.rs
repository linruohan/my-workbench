use super::*;
use serde_json::json;

#[test]
fn inject_host_tools_keeps_forge_tools_and_adds_task_list() {
    let mut body = json!({
        "tools": [{
            "type": "function",
            "function": { "name": "read_file", "parameters": { "type": "object" } }
        }]
    });
    inject_host_tools(&mut body);
    let names: Vec<_> = body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool.pointer("/function/name").and_then(Value::as_str))
        .collect();
    assert!(names.contains(&"read_file"));
    assert!(names.contains(&"task_list"));
}

#[test]
fn parse_openai_stream_collects_tool_call_fragments() {
    let body = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"task_list\",\"arguments\":\"{\\\"que\"}}]}}]}\n\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"ry\\\":\\\"a\\\"}\"}}]}}]}\n\ndata: [DONE]\n\n";
    let parsed = parse_openai_stream(body).unwrap();
    assert_eq!(parsed.tool_calls.len(), 1);
    assert_eq!(parsed.tool_calls[0].name, "task_list");
    assert_eq!(parsed.tool_calls[0].arguments["query"], "a");
}

#[test]
fn pending_host_round_is_reinjected_with_forge_results() {
    let pending = Mutex::new(HashMap::new());
    remember_pending(
        &pending,
        &[ToolCall {
            id: "forge-1".into(),
            name: "read_file".into(),
            arguments: json!({"path": "a.rs"}),
        }],
        vec![ToolCall {
            id: "host-1".into(),
            name: "task_list".into(),
            arguments: json!({}),
        }],
        vec![("host-1".into(), "1 个任务".into())],
    );
    let mut body = json!({
        "messages": [
            {
                "role": "assistant",
                "tool_calls": [{
                    "id": "forge-1",
                    "type": "function",
                    "function": { "name": "read_file", "arguments": "{\"path\":\"a.rs\"}" }
                }]
            },
            { "role": "tool", "tool_call_id": "forge-1", "content": "fn main() {}" }
        ]
    });
    inject_pending_host_round(&mut body, &pending, false);
    let names: Vec<_> = body["messages"][0]["tool_calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|call| call.pointer("/function/name").and_then(Value::as_str))
        .collect();
    assert_eq!(names, vec!["read_file", "task_list"]);
    assert_eq!(body["messages"][2]["tool_call_id"], "host-1");
    assert!(pending.lock().unwrap().is_empty());
}

#[test]
fn fwd_token_round_trips_https_origin_and_chat_path() {
    let origin = "https://openrouter.ai/api/v1";
    let base = proxy_base_url(18765, origin);
    let target = format!("{base}/chat/completions");
    assert_eq!(
        fwd_upstream_url(&target).as_deref(),
        Some("https://openrouter.ai/api/v1/chat/completions")
    );
    assert_eq!(
        fwd_upstream_url(&format!("/fwd/{}/models", encode_origin(origin))).as_deref(),
        Some("https://openrouter.ai/api/v1/models")
    );
}

#[test]
fn rewrite_ollama_stream_keeps_only_requested_calls() {
    let parsed = ParsedChat {
        text: String::new(),
        tool_calls: vec![ToolCall {
            id: "1".into(),
            name: "read_file".into(),
            arguments: json!({"path": "a.rs"}),
        }],
    };
    let stream = rewrite_stream(true, &parsed, &parsed.tool_calls);
    assert!(stream.contains("read_file"));
    assert!(stream.contains("\"done\":true"));
}
