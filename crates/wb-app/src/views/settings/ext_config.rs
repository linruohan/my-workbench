//! MCP / 子智能体 / 钩子的列表字段解析。界面只改已知字段，其余键原样保留。

use serde_json::{Map, Value, json};

pub(super) fn json_text(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

pub(super) fn json_enabled(value: &Value) -> bool {
    value
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

pub(super) fn mcp_args_text(value: &Value) -> String {
    value
        .get("args")
        .and_then(Value::as_array)
        .map(|args| {
            args.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

pub(super) fn parse_mcp_args(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

pub(super) fn mcp_entry(name: &str, command: &str, url: &str, args: &str) -> Result<Value, String> {
    let name = name.trim();
    let command = command.trim();
    let url = url.trim();
    if name.is_empty() {
        return Err("请填写 MCP 名称".into());
    }
    if command.is_empty() && url.is_empty() {
        return Err("请填写 command（stdio）或 url（HTTP）".into());
    }
    let mut entry = Map::new();
    entry.insert("name".into(), Value::String(name.to_string()));
    if !command.is_empty() {
        entry.insert("command".into(), Value::String(command.to_string()));
    }
    if !url.is_empty() {
        entry.insert("url".into(), Value::String(url.to_string()));
    }
    let parsed_args = parse_mcp_args(args);
    if !parsed_args.is_empty() {
        entry.insert(
            "args".into(),
            Value::Array(parsed_args.into_iter().map(Value::String).collect()),
        );
    }
    Ok(Value::Object(entry))
}

pub(super) fn subagent_entry(name: &str, description: &str, prompt: &str) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("请填写子智能体名称".into());
    }
    Ok(json!({
        "name": name,
        "description": description.trim(),
        "prompt": prompt.trim(),
    }))
}

pub(super) fn hook_entry(event: &str, title: &str) -> Result<Value, String> {
    let event = event.trim();
    let title = title.trim();
    if event.is_empty() {
        return Err("请填写钩子事件".into());
    }
    if title.is_empty() {
        return Err("请填写钩子标题".into());
    }
    Ok(json!({
        "event": event,
        "title": title,
        "enabled": true,
    }))
}

pub(super) fn same_name(value: &Value, name: &str) -> bool {
    json_text(value, &["name", "id"]).eq_ignore_ascii_case(name.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_entry_requires_name_and_endpoint() {
        assert!(mcp_entry("", "npx", "", "").is_err());
        assert!(mcp_entry("docs", "", "", "").is_err());
        let entry = mcp_entry("docs", "npx", "", "foo  bar").unwrap();
        assert_eq!(entry["name"], "docs");
        assert_eq!(entry["command"], "npx");
        assert_eq!(entry["args"], json!(["foo", "bar"]));
    }

    #[test]
    fn hook_and_subagent_need_identity() {
        assert!(subagent_entry("  ", "调研", "简洁").is_err());
        assert!(hook_entry("task_complete", "").is_err());
        let hook = hook_entry("task_complete", "完成提示").unwrap();
        assert_eq!(hook["enabled"], true);
    }
}
