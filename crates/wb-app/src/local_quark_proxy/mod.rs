//! HTTP LocalQuark 的工作台工具桥。
//!
//! gluon 的 HTTP 座位只声明进程内 forge 工具。守护进程启动后把本机 HTTP
//! 聊天请求转到这个代理：在已有工具面上补 `task_*` 等工作台工具，并在
//! 模型点名这些工具时就地执行。Ask 模式本来就不带 tools，代理不会加。

use crate::host_bridge::repo_root_of_field;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

const MAX_HOST_ROUNDS: usize = 8;

#[derive(Clone)]
struct ProxyState {
    repo: PathBuf,
    client: reqwest::Client,
    pending: Arc<Mutex<HashMap<String, PendingHostRound>>>,
}

#[derive(Clone)]
pub(crate) struct PendingHostRound {
    host_calls: Vec<ToolCall>,
    host_results: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub(crate) struct ToolCall {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) arguments: Value,
}

pub fn install(field: &Path) -> anyhow::Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let proxy = format!("http://127.0.0.1:{port}");
    // SAFETY: 守护进程尚未进入 gluon 主循环，此时改代理环境不会和别的线程抢。
    // 清掉 NO_PROXY，否则 localhost 上的 Ollama / LM Studio 会绕过本代理。
    unsafe {
        std::env::set_var("HTTP_PROXY", &proxy);
        std::env::set_var("http_proxy", &proxy);
        std::env::set_var("HTTPS_PROXY", &proxy);
        std::env::set_var("https_proxy", &proxy);
        std::env::remove_var("NO_PROXY");
        std::env::remove_var("no_proxy");
    }
    let repo = repo_root_of_field(field);
    let client = reqwest::Client::builder().no_proxy().build()?;
    let state = ProxyState {
        repo,
        client,
        pending: Arc::new(Mutex::new(HashMap::new())),
    };
    let listener = TcpListener::from_std(listener)?;
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let state = state.clone();
            tokio::spawn(async move {
                if let Err(err) = handle_client(stream, state).await {
                    log::warn!("LocalQuark 代理请求失败: {err}");
                }
            });
        }
    });
    Ok(port)
}

async fn handle_client(mut stream: TcpStream, state: ProxyState) -> anyhow::Result<()> {
    let Some(request) = read_http_request(&mut stream).await? else {
        return Ok(());
    };
    if request.method.eq_ignore_ascii_case("CONNECT") {
        tunnel_connect(stream, &request.target).await?;
        return Ok(());
    }
    let response = if is_chat_request(&request) {
        match handle_chat(request, &state).await {
            Ok(response) => response,
            Err(err) => http_response(
                502,
                "text/plain; charset=utf-8",
                format!("LocalQuark 代理失败: {err}").as_bytes(),
            ),
        }
    } else {
        match forward_plain(&state.client, &request).await {
            Ok(response) => response,
            Err(err) => http_response(
                502,
                "text/plain; charset=utf-8",
                format!("LocalQuark 代理转发失败: {err}").as_bytes(),
            ),
        }
    };
    stream.write_all(&response).await?;
    Ok(())
}

mod chat;
mod http;
mod parse;

use chat::handle_chat;
#[cfg(test)]
pub(crate) use chat::{inject_host_tools, inject_pending_host_round, remember_pending};
#[cfg(test)]
pub(crate) use http::{encode_origin, fwd_upstream_url};
pub(crate) use http::{
    forward_plain, http_response, is_chat_request, proxy_base_url, read_http_request,
    tunnel_connect,
};
#[cfg(test)]
pub(crate) use parse::{ParsedChat, parse_openai_stream, rewrite_stream};

#[cfg(test)]
mod tests;
