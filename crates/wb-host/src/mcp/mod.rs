//! Minimal MCP clients: stdio (Content-Length / newline JSON) and HTTP (JSON-RPC POST).

mod frame;
mod http;
mod stdio;
#[cfg(test)]
mod tests;

pub use http::mcp_http_call;
pub use stdio::mcp_stdio_call;

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…[truncated]", &s[..max])
    }
}
