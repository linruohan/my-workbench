//! MCP stdio 帧：Content-Length 或单行 JSON。

use anyhow::Result;
use serde_json::Value;

pub(crate) fn pull_message(buf: &mut Vec<u8>) -> Result<Option<Value>> {
    if buf.is_empty() {
        return Ok(None);
    }
    if buf[0] == b'{' {
        if let Some(end) = buf.iter().position(|b| *b == b'\n') {
            let line = buf.drain(..=end).collect::<Vec<_>>();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            if line.is_empty() {
                return Ok(None);
            }
            return Ok(Some(serde_json::from_str(line)?));
        }
        return Ok(None);
    }
    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| buf.windows(2).position(|w| w == b"\n\n"));
    let Some(header_end) = header_end else {
        return Ok(None);
    };
    let sep_len = if buf.get(header_end..header_end + 4) == Some(b"\r\n\r\n") {
        4
    } else {
        2
    };
    let header = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let len = header
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") {
                v.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .ok_or_else(|| anyhow::anyhow!("MCP 帧缺少 Content-Length"))?;
    let start = header_end + sep_len;
    if buf.len() < start + len {
        return Ok(None);
    }
    let body = buf[start..start + len].to_vec();
    buf.drain(..start + len);
    Ok(Some(serde_json::from_slice(&body)?))
}
