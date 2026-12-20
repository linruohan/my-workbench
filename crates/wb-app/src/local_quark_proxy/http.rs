//! LocalQuark 代理的 HTTP 读写、转发与 CONNECT 隧道。

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub(crate) struct HttpRequest {
    pub(crate) method: String,
    pub(crate) target: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

pub(crate) async fn read_http_request(
    stream: &mut TcpStream,
) -> anyhow::Result<Option<HttpRequest>> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(header_end) = find_header_end(&buf) {
            let header_text = String::from_utf8_lossy(&buf[..header_end]).into_owned();
            let mut lines = header_text.split("\r\n");
            let start = lines.next().unwrap_or_default();
            let mut parts = start.split_whitespace();
            let method = parts.next().unwrap_or("GET").to_string();
            let target = parts.next().unwrap_or("/").to_string();
            let mut headers = Vec::new();
            let mut content_length = 0usize;
            for line in lines {
                if line.is_empty() {
                    continue;
                }
                if let Some((name, value)) = line.split_once(':') {
                    let name = name.trim().to_string();
                    let value = value.trim().to_string();
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = value.parse().unwrap_or(0);
                    }
                    headers.push((name, value));
                }
            }
            let mut body = buf[header_end + 4..].to_vec();
            while body.len() < content_length {
                let n = stream.read(&mut tmp).await?;
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&tmp[..n]);
            }
            body.truncate(content_length);
            return Ok(Some(HttpRequest {
                method,
                target,
                headers,
                body,
            }));
        }
        if buf.len() > 1024 * 1024 {
            anyhow::bail!("请求头过大");
        }
    }
}

pub(crate) fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
}

pub(crate) fn is_chat_request(request: &HttpRequest) -> bool {
    if !request.method.eq_ignore_ascii_case("POST") {
        return false;
    }
    let path = request_path(&request.target);
    path.ends_with("/chat/completions") || path.ends_with("/api/chat")
}

pub(crate) fn request_path(target: &str) -> String {
    if let Ok(url) = reqwest::Url::parse(target) {
        url.path().to_string()
    } else {
        target.split('?').next().unwrap_or(target).to_string()
    }
}

pub(crate) fn request_url(request: &HttpRequest) -> anyhow::Result<String> {
    if let Some(url) = fwd_upstream_url(&request.target) {
        return Ok(url);
    }
    if request.target.starts_with("http://") || request.target.starts_with("https://") {
        if let Ok(parsed) = reqwest::Url::parse(&request.target) {
            if let Some(url) = fwd_upstream_url(parsed.path()) {
                return Ok(url);
            }
        }
        return Ok(request.target.clone());
    }
    let host = request
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.as_str())
        .unwrap_or("127.0.0.1");
    Ok(format!("http://{host}{}", request.target))
}

pub fn encode_origin(origin: &str) -> String {
    base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        origin.trim_end_matches('/').as_bytes(),
    )
}

pub fn proxy_base_url(port: u16, origin: &str) -> String {
    format!("http://127.0.0.1:{port}/fwd/{}", encode_origin(origin))
}

pub(crate) fn fwd_upstream_url(target: &str) -> Option<String> {
    let path = request_path(target);
    let rest = path.strip_prefix("/fwd/")?;
    let (token, suffix) = rest.split_once('/').unwrap_or((rest, ""));
    let bytes =
        base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, token).ok()?;
    let origin = String::from_utf8(bytes).ok()?;
    let origin = origin.trim_end_matches('/');
    if suffix.is_empty() {
        Some(origin.to_string())
    } else {
        Some(format!("{origin}/{suffix}"))
    }
}
pub(crate) async fn forward_plain(
    client: &reqwest::Client,
    request: &HttpRequest,
) -> anyhow::Result<Vec<u8>> {
    let url = request_url(request)?;
    let method = reqwest::Method::from_bytes(request.method.as_bytes())?;
    let mut req = client.request(method, url);
    for (name, value) in &request.headers {
        if name.eq_ignore_ascii_case("host")
            || name.eq_ignore_ascii_case("content-length")
            || name.eq_ignore_ascii_case("proxy-connection")
            || name.eq_ignore_ascii_case("connection")
        {
            continue;
        }
        req = req.header(name, value);
    }
    if !request.body.is_empty() {
        req = req.body(request.body.clone());
    }
    let resp = req.send().await?;
    let status = resp.status();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    let bytes = resp.bytes().await?;
    Ok(http_response(status.as_u16(), &content_type, &bytes))
}

pub(crate) async fn tunnel_connect(mut client: TcpStream, target: &str) -> anyhow::Result<()> {
    let mut upstream = TcpStream::connect(target).await?;
    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    tokio::io::copy_bidirectional(&mut client, &mut upstream).await?;
    Ok(())
}

pub(crate) fn http_response(status: u16, content_type: &str, body: &[u8]) -> Vec<u8> {
    let reason = if status == 200 { "OK" } else { "ERR" };
    let mut out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}
