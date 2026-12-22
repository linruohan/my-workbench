//! stdio MCP：拉起进程并按帧读写。

use super::frame::pull_message;
use super::truncate;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Connect to a stdio MCP server, initialize, then list tools or call one.
pub fn mcp_stdio_call(
    command: &str,
    args: &[String],
    tool: Option<&str>,
    arguments: &Value,
    timeout: Duration,
) -> Result<String> {
    let command = command.trim();
    if command.is_empty() {
        bail!("MCP 服务器没有 command（HTTP 请走 mcp_http_call / 配置 url）");
    }
    let mut child = Command::new(command)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("启动 MCP 失败：{command}"))?;
    let mut stdin = child.stdin.take().context("MCP stdin")?;
    let stdout = child.stdout.take().context("MCP stdout")?;
    let incoming = Arc::new(Mutex::new(Vec::<u8>::new()));
    let capture = incoming.clone();
    thread::spawn(move || {
        let mut stdout = stdout;
        let mut tmp = [0u8; 4096];
        loop {
            match stdout.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => capture.lock().unwrap().extend_from_slice(&tmp[..n]),
            }
        }
    });
    let deadline = Instant::now() + timeout;

    write_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "my-workbench", "version": "0.1.27" }
            }
        }),
    )?;
    let init = read_until_id(&incoming, 1, deadline)?;
    if let Some(err) = init.get("error") {
        let _ = child.kill();
        bail!("MCP initialize 失败：{err}");
    }
    write_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
    )?;

    let (id, method, params) = if let Some(name) = tool.filter(|s| !s.is_empty()) {
        (
            2,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    } else {
        (2, "tools/list", json!({}))
    };
    write_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }),
    )?;
    let reply = match read_until_id(&incoming, id, deadline) {
        Ok(v) => v,
        Err(e) => {
            let _ = child.kill();
            return Err(e);
        }
    };
    let _ = child.kill();
    if let Some(err) = reply.get("error") {
        bail!("MCP {method} 失败：{err}");
    }
    let body = reply.get("result").cloned().unwrap_or(reply);
    let text = serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string());
    Ok(truncate(&text, 12_000))
}

fn write_msg(stdin: &mut impl Write, msg: &Value) -> Result<()> {
    let body = serde_json::to_vec(msg)?;
    write!(stdin, "Content-Length: {}\r\n\r\n", body.len())?;
    stdin.write_all(&body)?;
    stdin.flush()?;
    Ok(())
}

fn read_until_id(incoming: &Mutex<Vec<u8>>, id: i64, deadline: Instant) -> Result<Value> {
    let mut buf = Vec::new();
    loop {
        if Instant::now() >= deadline {
            bail!("MCP 响应超时");
        }
        {
            let mut src = incoming.lock().unwrap();
            if !src.is_empty() {
                buf.append(&mut src);
            }
        }
        if let Some(msg) = pull_message(&mut buf)? {
            if msg.get("id").and_then(|v| v.as_i64()) == Some(id) {
                return Ok(msg);
            }
            continue;
        }
        thread::sleep(Duration::from_millis(30));
    }
}
