//! 模型列表响应解析。

use anyhow::{Context, Result};
use serde_json::Value;

pub(super) fn trim_error(body: &str) -> String {
    let text = body.trim();
    let count = text.chars().count();
    if count <= 180 {
        return text.to_string();
    }
    let mut short = text.chars().take(180).collect::<String>();
    short.push('…');
    short
}

pub(crate) fn parse_model_ids(body: &str) -> Result<Vec<String>> {
    let value: Value = serde_json::from_str(body).context("模型列表不是 JSON")?;
    let mut ids = Vec::new();
    collect_model_ids(&value, &mut ids);
    if ids.is_empty() {
        anyhow::bail!("响应里没有模型 id");
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

pub(super) fn collect_model_ids(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(id) => push_id(id, out),
        Value::Array(items) => {
            for item in items {
                push_model_item(item, out);
            }
        }
        Value::Object(map) => {
            for key in ["data", "models", "model"] {
                if let Some(child) = map.get(key) {
                    collect_model_ids(child, out);
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

pub(super) fn push_model_item(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(id) => push_id(id, out),
        Value::Object(map) => {
            for key in ["id", "name", "model"] {
                if let Some(id) = map.get(key).and_then(Value::as_str) {
                    push_id(id, out);
                    return;
                }
            }
        }
        _ => {}
    }
}

pub(super) fn push_id(id: &str, out: &mut Vec<String>) {
    let id = id.trim();
    if !id.is_empty() {
        out.push(id.to_string());
    }
}
