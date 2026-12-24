//! HTTP MCP：JSON-RPC POST 与 SSE / JSON 响应。

use super::truncate;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::time::Duration;

/// Connect to an HTTP MCP endpoint (Streamable HTTP / JSON-RPC POST), initialize, then list or call.
pub fn mcp_http_call(
    url: &str,
    tool: Option<&str>,
    arguments: &Value,
    timeout: Duration,
) -> Result<String> {
    let url = url.trim();
    if url.is_empty() {
        bail!("MCP url 为空");
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
        .context("创建 HTTP 客户端失败")?;

    let mut session = String::new();
    let init = http_rpc(
        &client,
        url,
        &mut session,
        1,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "my-workbench", "version": "0.1.28" }
        }),
    )?;
    if let Some(err) = init.get("error") {
        bail!("MCP initialize 失败：{err}");
    }
    let _ = http_notify(
        &client,
        url,
        &session,
        "notifications/initialized",
        json!({}),
    );

    let (id, method, params) = if let Some(name) = tool.filter(|s| !s.is_empty()) {
        (
            2,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    } else {
        (2, "tools/list", json!({}))
    };
    let reply = http_rpc(&client, url, &mut session, id, method, params)?;
    if let Some(err) = reply.get("error") {
        bail!("MCP {method} 失败：{err}");
    }
    let body = reply.get("result").cloned().unwrap_or(reply);
    let text = serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string());
    Ok(truncate(&text, 12_000))
}

fn http_rpc(
    client: &reqwest::blocking::Client,
    url: &str,
    session: &mut String,
    id: i64,
    method: &str,
    params: Value,
) -> Result<Value> {
    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }));
    if !session.is_empty() {
        req = req.header("Mcp-Session-Id", session.as_str());
    }
    let resp = req.send().context("MCP HTTP 请求失败")?;
    if let Some(sid) = resp.headers().get("mcp-session-id") {
        if let Ok(s) = sid.to_str() {
            if !s.is_empty() {
                *session = s.to_string();
            }
        }
    }
    let status = resp.status();
    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let text = resp.text().context("读取 MCP HTTP 响应失败")?;
    if !status.is_success() {
        bail!("MCP HTTP {status}: {}", truncate(&text, 500));
    }
    parse_http_rpc_body(&text, &ctype, id)
}

fn http_notify(
    client: &reqwest::blocking::Client,
    url: &str,
    session: &str,
    method: &str,
    params: Value,
) -> Result<()> {
    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }));
    if !session.is_empty() {
        req = req.header("Mcp-Session-Id", session);
    }
    let _ = req.send();
    Ok(())
}

pub(super) fn parse_http_rpc_body(text: &str, content_type: &str, id: i64) -> Result<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        bail!("MCP HTTP 响应为空");
    }
    if content_type.contains("text/event-stream")
        || trimmed.starts_with("event:")
        || trimmed.contains("\ndata:")
    {
        let mut last: Option<Value> = None;
        for line in trimmed.lines() {
            let line = line.trim();
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data.is_empty() || data == "[DONE]" {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if v.get("id").and_then(|x| x.as_i64()) == Some(id) {
                    return Ok(v);
                }
                last = Some(v);
            }
        }
        if let Some(v) = last {
            return Ok(v);
        }
        bail!("MCP SSE 响应中未找到 id={id}");
    }
    let v: Value = serde_json::from_str(trimmed).context("解析 MCP JSON 失败")?;
    Ok(v)
}
