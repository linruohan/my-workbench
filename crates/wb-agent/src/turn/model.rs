//! 模型请求、OpenAI 消息映射与回复解析。

use super::*;

pub(in crate::turn) fn history_to_openai(history: &[AgentMessage]) -> Vec<Value> {
    let mut messages = Vec::new();
    for m in history.iter().rev().take(30).rev() {
        match m.role {
            AgentRole::User => {
                messages.push(json!({ "role": "user", "content": m.content }));
            }
            AgentRole::Assistant => {
                if let Some(ref calls) = m.tool_calls_json {
                    if let Ok(parsed) = serde_json::from_str::<Vec<PlannedCall>>(calls) {
                        messages.push(assistant_openai_message(&ModelReply {
                            content: m.content.clone(),
                            tool_calls: parsed,
                            ..ModelReply::default()
                        }));
                        continue;
                    }
                }
                messages.push(json!({ "role": "assistant", "content": m.content }));
            }
            AgentRole::System => {
                messages.push(json!({ "role": "system", "content": m.content }));
            }
            AgentRole::Tool => {
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": m.tool_call_id.clone().unwrap_or_default(),
                    "content": m.content,
                }));
            }
        }
    }
    messages
}

pub(in crate::turn) fn assistant_openai_message(reply: &ModelReply) -> Value {
    if reply.tool_calls.is_empty() {
        return json!({ "role": "assistant", "content": reply.content });
    }
    let tool_calls: Vec<Value> = reply
        .tool_calls
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "type": "function",
                "function": {
                    "name": c.name,
                    "arguments": c.args.to_string(),
                }
            })
        })
        .collect();
    json!({
        "role": "assistant",
        "content": if reply.content.is_empty() { Value::Null } else { Value::String(reply.content.clone()) },
        "tool_calls": tool_calls,
    })
}

pub(in crate::turn) fn openai_tools_schema() -> Vec<Value> {
    all_tools()
        .into_iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                }
            })
        })
        .collect()
}

pub(in crate::turn) fn agent_system_content(prefs: &wb_domain::AppPrefs) -> Option<String> {
    let mut parts = Vec::new();
    let personality = prefs
        .agent
        .personality
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    if !prefs.agent.memories.is_empty() {
        let personality = personality.unwrap_or("你是工作台助手。");
        parts.push(format!(
            "{personality}\n记忆：{}",
            prefs.agent.memories.join("；")
        ));
    } else if let Some(personality) = personality {
        parts.push(personality.to_string());
    }
    let skills = active_skills(&prefs.agent);
    if !skills.is_empty() {
        let shown = skills.len().min(80);
        let lines = skills
            .iter()
            .take(shown)
            .map(|skill| {
                if skill.summary.is_empty() {
                    format!("- {}", skill.name)
                } else {
                    format!("- {}：{}", skill.name, skill.summary)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let extra = if skills.len() > shown {
            format!(
                "\n其余 {} 个技能请调用 skill_list 查看。",
                skills.len() - shown
            )
        } else {
            String::new()
        };
        parts.push(format!(
            "已启用技能（下面是短描述；需要完整说明时调用 skill_load，name 为技能名）：\n{lines}{extra}"
        ));
    }
    parts.push(wb_host::managed_tools_brief());
    parts.push(
        "调用本机工具前先看上面的可用名单。未安装、获取失败或已关闭的工具不要调用。shell、bash、pwsh、job_start、terminal_send 和 host_tool_run 都会拒绝它们。"
            .into(),
    );
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

pub(in crate::turn) async fn call_remote_model(
    thread: &AgentThread,
    messages: &[Value],
    proxy: Option<&str>,
    with_tools: bool,
    on_event: &mut (impl FnMut(StreamEvent) + Send),
    cancel: Option<&AtomicBool>,
) -> Result<ModelReply> {
    let providers = load_providers();
    let (provider_id, model_id) = split_model_ref(&thread.model_ref);
    let provider = providers
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .ok_or_else(|| anyhow::anyhow!("未知 provider: {provider_id}"))?;
    if !provider.enabled {
        anyhow::bail!("供应商「{}」已停用", provider.name);
    }
    let creds = load_credentials();
    let key = creds.keys.get(&provider.id).map(|s| s.as_str());
    if provider.api_key_required && key.map(str::trim).unwrap_or("").is_empty() {
        anyhow::bail!("供应商「{}」调用前必须有密钥", provider.name);
    }

    let mut msgs = messages.to_vec();
    if let Ok(prefs) = wb_store::load_prefs()
        && let Some(content) = agent_system_content(&prefs)
    {
        msgs.insert(0, json!({ "role": "system", "content": content }));
    }
    let mut body = json!({
        "model": model_id,
        "messages": msgs,
    });
    if with_tools {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("tools".into(), Value::Array(openai_tools_schema()));
        }
    }

    let resp = chat_completions_stream(
        &provider.base_url,
        key,
        &body,
        proxy,
        |delta| {
            if !delta.content.is_empty() {
                on_event(StreamEvent::Text(delta.content));
            }
            for (_, _, name, _) in delta.tool_call_parts {
                if let Some(name) = name {
                    if !name.is_empty() {
                        on_event(StreamEvent::Tool { name });
                    }
                }
            }
        },
        cancel,
    )
    .await?;
    Ok(parse_model_reply(&resp))
}

pub(in crate::turn) fn parse_model_reply(resp: &Value) -> ModelReply {
    let message = resp.pointer("/choices/0/message");
    let content = message
        .and_then(|m| m.get("content"))
        .and_then(|v| if v.is_null() { Some("") } else { v.as_str() })
        .unwrap_or("（空响应）")
        .to_string();

    let mut tool_calls = Vec::new();
    if let Some(arr) = message
        .and_then(|m| m.get("tool_calls"))
        .and_then(|v| v.as_array())
    {
        for (i, item) in arr.iter().enumerate() {
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("call-{i}"));
            let name = item
                .pointer("/function/name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let args_raw = item
                .pointer("/function/arguments")
                .and_then(|v| v.as_str())
                .unwrap_or("{}");
            let args = serde_json::from_str(args_raw).unwrap_or_else(|_| json!({}));
            tool_calls.push(PlannedCall { id, name, args });
        }
    }

    let usage = resp.get("usage");
    ModelReply {
        content,
        tool_calls,
        prompt_tokens: usage
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(|v| v.as_u64()),
        completion_tokens: usage
            .and_then(|u| u.get("completion_tokens"))
            .and_then(|v| v.as_u64()),
    }
}

pub(in crate::turn) fn split_model_ref(model_ref: &str) -> (String, String) {
    if let Some((a, b)) = model_ref.split_once('/') {
        (a.to_string(), b.to_string())
    } else {
        (model_ref.to_string(), model_ref.to_string())
    }
}
