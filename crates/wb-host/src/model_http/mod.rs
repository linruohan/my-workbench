use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::OnceLock;
use wb_domain::ProviderKind;

/// Shared HTTP client for JSON requests and streaming (model list, probe, chat completions, …).
///
/// Reusing one client keeps the connection pool alive, so repeated calls to the
/// same provider reuse an existing TCP/TLS connection instead of paying a fresh
/// handshake every time. A per-request proxy still needs its own client.
fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .expect("shared reqwest client")
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHttpRequest {
    pub url: String,
    pub method: String,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub proxy: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHttpResponse {
    pub status: u16,
    pub body: String,
}

pub async fn model_http(req: ModelHttpRequest) -> Result<ModelHttpResponse> {
    let proxy = req.proxy.as_deref().filter(|s| !s.is_empty());
    let owned;
    let client = if let Some(proxy) = proxy {
        owned = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(180))
            .proxy(reqwest::Proxy::all(proxy).context("无效代理地址")?)
            .build()?;
        &owned
    } else {
        shared_http_client()
    };
    let method = match req.method.to_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        _ => reqwest::Method::POST,
    };
    let mut request = client.request(method, &req.url);
    for (k, v) in &req.headers {
        request = request.header(k, v);
    }
    if let Some(body) = &req.body {
        request = request.body(body.clone());
    }
    let resp = request.send().await.context("模型请求失败")?;
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Ok(ModelHttpResponse { status, body })
}

/// 把供应商 Base URL 收成模型列表地址。
///
/// 配置里的 Base URL 有时带当前接口路径（`/chat/completions`、`/responses`、`/messages`）。
/// 列表请求去掉这段，再访问同一主机上的 `/models`。
pub fn provider_api_root(base_url: &str) -> Result<String> {
    let mut root = base_url.trim().trim_end_matches('/').to_string();
    if root.is_empty() {
        anyhow::bail!("Base URL 为空");
    }
    for suffix in ["/chat/completions", "/responses", "/messages", "/models"] {
        if let Some(stripped) = root.strip_suffix(suffix) {
            root = stripped.trim_end_matches('/').to_string();
            break;
        }
    }
    if root.is_empty() {
        anyhow::bail!("Base URL 为空");
    }
    Ok(root)
}

pub fn provider_models_url(base_url: &str) -> Result<String> {
    Ok(format!("{}/models", provider_api_root(base_url)?))
}

/// 按当前 API 格式拼出连通性探测地址。
pub fn probe_model_url(base_url: &str, kind: ProviderKind) -> Result<String> {
    let root = provider_api_root(base_url)?;
    let path = match kind {
        ProviderKind::AnthropicMessages => "messages",
        ProviderKind::OpenaiResponses => "responses",
        ProviderKind::OpenaiChatCompletions | ProviderKind::Builtin => "chat/completions",
    };
    Ok(format!("{root}/{path}"))
}

/// 用该供应商自己的接口和密钥发一条短请求，确认这个模型能连上。
pub async fn probe_provider_model(
    base_url: &str,
    api_key: Option<&str>,
    proxy: Option<&str>,
    kind: ProviderKind,
    model_id: &str,
) -> Result<()> {
    let url = probe_model_url(base_url, kind)?;
    let anthropic = kind == ProviderKind::AnthropicMessages;
    let mut headers = vec![
        ("Accept".into(), "application/json".into()),
        ("Content-Type".into(), "application/json".into()),
    ];
    if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
        if anthropic {
            headers.push(("x-api-key".into(), key.to_string()));
            headers.push(("anthropic-version".into(), "2023-06-01".into()));
        } else {
            headers.push(("Authorization".into(), format!("Bearer {key}")));
        }
    }
    let body = if anthropic {
        json!({
            "model": model_id,
            "max_tokens": 16,
            "messages": [{"role": "user", "content": "ping"}]
        })
    } else if kind == ProviderKind::OpenaiResponses {
        json!({
            "model": model_id,
            "max_output_tokens": 16,
            "input": "ping"
        })
    } else {
        json!({
            "model": model_id,
            "max_tokens": 16,
            "messages": [{"role": "user", "content": "ping"}]
        })
    };
    let resp = model_http(ModelHttpRequest {
        url,
        method: "POST".into(),
        headers,
        body: Some(body.to_string()),
        proxy: proxy.map(str::to_string),
    })
    .await?;
    if resp.status >= 400 {
        anyhow::bail!("HTTP {}: {}", resp.status, trim_error(&resp.body));
    }
    Ok(())
}

/// `GET {baseURL}/models`，兼容 OpenAI `data[].id` 与 Ollama `models[].name`。
///
/// `anthropic` 为真时用该供应商自己的 `x-api-key`，否则用它自己的 Bearer 密钥。
pub async fn list_provider_models(
    base_url: &str,
    api_key: Option<&str>,
    proxy: Option<&str>,
    anthropic: bool,
) -> Result<Vec<String>> {
    let url = provider_models_url(base_url)?;
    let mut headers = vec![("Accept".into(), "application/json".into())];
    if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
        if anthropic {
            headers.push(("x-api-key".into(), key.to_string()));
            headers.push(("anthropic-version".into(), "2023-06-01".into()));
        } else {
            headers.push(("Authorization".into(), format!("Bearer {key}")));
        }
    }
    let resp = model_http(ModelHttpRequest {
        url,
        method: "GET".into(),
        headers,
        body: None,
        proxy: proxy.map(str::to_string),
    })
    .await?;
    if resp.status >= 400 {
        anyhow::bail!("HTTP {}: {}", resp.status, trim_error(&resp.body));
    }
    parse_model_ids(&resp.body)
}

use parse::trim_error;

mod parse;
mod stream;

pub(crate) use parse::parse_model_ids;
pub use stream::*;

#[cfg(test)]
mod tests {
    use super::{parse_model_ids, probe_model_url, provider_models_url};
    use wb_domain::ProviderKind;

    #[test]
    fn openai_list_uses_data_ids() {
        let ids = parse_model_ids(r#"{"data":[{"id":"gpt-4o"},{"id":"gpt-4o-mini"}]}"#).unwrap();
        assert_eq!(ids, vec!["gpt-4o".to_string(), "gpt-4o-mini".to_string()]);
    }

    #[test]
    fn ollama_list_uses_model_names() {
        let ids =
            parse_model_ids(r#"{"models":[{"name":"qwen2.5"},{"name":"llama3.2"}]}"#).unwrap();
        assert_eq!(ids, vec!["llama3.2".to_string(), "qwen2.5".to_string()]);
    }

    #[test]
    fn models_url_strips_the_current_api_path() {
        assert_eq!(
            provider_models_url("https://api.example.com/v1").unwrap(),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            provider_models_url("https://api.example.com/v1/chat/completions").unwrap(),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            provider_models_url("https://api.example.com/v1/responses/").unwrap(),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            provider_models_url("https://api.anthropic.com/v1/messages").unwrap(),
            "https://api.anthropic.com/v1/models"
        );
    }

    #[test]
    fn probe_url_follows_the_api_format() {
        assert_eq!(
            probe_model_url(
                "https://api.example.com/v1",
                ProviderKind::OpenaiChatCompletions
            )
            .unwrap(),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(
            probe_model_url(
                "https://api.example.com/v1/chat/completions",
                ProviderKind::OpenaiResponses
            )
            .unwrap(),
            "https://api.example.com/v1/responses"
        );
        assert_eq!(
            probe_model_url(
                "https://api.anthropic.com/v1",
                ProviderKind::AnthropicMessages
            )
            .unwrap(),
            "https://api.anthropic.com/v1/messages"
        );
    }
}
