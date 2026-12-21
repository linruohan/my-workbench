//! 工作台宿主工具的共用执行入口。
//!
//! MCP 启动壳和 LocalQuark 代理都走这里：普通工具经 `update_store` 落盘，
//! 子智能体改开 Hadron 会话。

#![allow(dead_code)]

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use wb_domain::{NotificationKind, now_ms};

pub fn repo_root_of_workspace(start: &Path) -> PathBuf {
    for ancestor in start.ancestors() {
        if ancestor.file_name().is_some_and(|name| name == ".hadron") {
            return ancestor
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| ancestor.to_path_buf());
        }
    }
    start.to_path_buf()
}

pub fn repo_root_of_field(field: &Path) -> PathBuf {
    repo_root_of_workspace(field)
}

pub fn is_host_tool(name: &str) -> bool {
    wb_domain::builtin_host_tools()
        .iter()
        .any(|tool| tool.name == name)
}

pub fn dispatch_host_tool(root: &str, name: &str, args: &Value) -> Result<String, String> {
    dispatch_host_tool_with_gate(root, name, args, false)
}

/// LocalQuark 代理自己执行宿主工具，不会经过 Hadron 座位审批，这里按工作区模式拦截。
pub fn dispatch_host_tool_enforcing_mode(
    root: &str,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    dispatch_host_tool_with_gate(root, name, args, true)
}

fn dispatch_host_tool_with_gate(
    root: &str,
    name: &str,
    args: &Value,
    enforce_mode: bool,
) -> Result<String, String> {
    if enforce_mode {
        enforce_host_tool_gate(root, name)?;
    }
    match name {
        "subagent" => spawn_hadron_subagent(root, args),
        "list_agents"
            if args
                .get("threadId")
                .and_then(|value| value.as_str())
                .is_none_or(|id| id.trim().is_empty()) =>
        {
            list_hadron_subagents(root)
        }
        "send_message" => send_hadron_subagent_message(root, args),
        "interrupt_agent" => interrupt_hadron_subagent(root, args),
        _ => call_host_tool(root, name, args),
    }
}

fn enforce_host_tool_gate(root: &str, name: &str) -> Result<(), String> {
    use wb_domain::{AgentPermissionMode, ToolGate};
    let mode = match wb_hadron::model::workspace_global_mode_label(&repo_root_of_workspace(
        Path::new(root),
    )) {
        "write" => AgentPermissionMode::Write,
        "auto" => AgentPermissionMode::Auto,
        "bypass" => AgentPermissionMode::Bypass,
        _ => AgentPermissionMode::Ask,
    };
    match wb_agent::check_gate(name, mode) {
        ToolGate::Run => Ok(()),
        ToolGate::Block => Err(format!("当前权限不允许执行工具 {name}")),
        ToolGate::Ask => Err(format!(
            "当前是确认模式，工具 {name} 需要先批准。请在会话里把权限调到 write / auto / bypass 后再试。"
        )),
    }
}

fn call_host_tool(root: &str, name: &str, args: &Value) -> Result<String, String> {
    match wb_store::update_store(|repo| wb_agent::execute_tool(repo, name, args, Some(root))) {
        Ok(Ok(result)) if result.ok => Ok(result.content),
        Ok(Ok(result)) => Err(result.content),
        Ok(Err(err)) => Err(err.to_string()),
        Err(err) => Err(format!("{err:#}")),
    }
}

fn spawn_hadron_subagent(root: &str, args: &Value) -> Result<String, String> {
    let name = arg_str(args, "name").ok_or_else(|| "请提供 name".to_string())?;
    let task = arg_str(args, "task")
        .or_else(|| arg_str(args, "prompt"))
        .ok_or_else(|| "请提供 task".to_string())?;
    let wait = args
        .get("wait")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let prefs = wb_store::load_prefs().unwrap_or_default();
    let def = prefs.agent.subagents.iter().find(|item| {
        item.get("name")
            .and_then(|value| value.as_str())
            .is_some_and(|item_name| item_name.eq_ignore_ascii_case(name))
    });
    let prompt = def
        .and_then(|item| item.get("prompt").and_then(|value| value.as_str()))
        .unwrap_or("你是一个专注的子智能体，请完成交给你的任务。");
    let description = def
        .and_then(|item| item.get("description").and_then(|value| value.as_str()))
        .unwrap_or(name);

    let repo = repo_root_of_workspace(Path::new(root));
    let session_id = format!("subagent-{}", now_ms());
    let field = wb_hadron::app::session_field_path(&repo, &session_id);
    let sessions_dir = repo.join(".hadron").join("sessions");
    mark_session_live(&sessions_dir, &session_id).map_err(|err| err.to_string())?;
    if let Some(parent) = field.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let title = format!("子智能体 {name}");
    wb_hadron::session::rename_session(&field, &title).map_err(|err| err.to_string())?;
    let body = format!("【子智能体 {name} · {description}】\n{prompt}\n\n任务：{task}");
    wb_hadron::app::deliver_human_message(&field, &body).map_err(|err| format!("{err:#}"))?;

    let notice = format!("已在会话 {session_id} 启动。可在左侧会话列表打开「{title}」。");
    let _ = wb_store::update_store(|repo| {
        repo.push_notification(NotificationKind::Agent, &title, &notice, Some(&session_id));
    });

    if !wait {
        return Ok(format!(
            "子智能体 {name} 已启动\nagentId = {session_id}\n{notice}"
        ));
    }
    match wait_for_quark_reply(&field, Duration::from_secs(600)) {
        Some(reply) => Ok(format!(
            "子智能体 {name} 已完成\nagentId = {session_id}\n{reply}"
        )),
        None => Err(format!(
            "子智能体 {name} 已启动，但等待回复超时。请打开会话 {session_id} 查看。"
        )),
    }
}

fn list_hadron_subagents(root: &str) -> Result<String, String> {
    let repo = repo_root_of_workspace(Path::new(root));
    let sessions_dir = repo.join(".hadron").join("sessions");
    let mut lines = Vec::new();
    for session in wb_hadron::model::list_sessions(&sessions_dir) {
        if !session.id.starts_with("subagent-") {
            continue;
        }
        let label = session.name.unwrap_or_else(|| session.id.clone());
        lines.push(format!("- {} · {}", session.id, label));
    }
    if lines.is_empty() {
        Ok("没有托管子智能体".into())
    } else {
        Ok(lines.join("\n"))
    }
}

pub fn mark_session_live(sessions_dir: &Path, session_id: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(sessions_dir)?;
    let path = sessions_dir.join("archived.json");
    let mut ids: Vec<String> = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => std::fs::read_dir(sessions_dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|entry| entry.path().is_dir())
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .filter(|id| id != session_id)
                    .collect()
            })
            .unwrap_or_default(),
    };
    ids.retain(|id| id != session_id);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(&ids).unwrap_or_else(|_| b"[]".to_vec()),
    )?;
    std::fs::rename(tmp, path)
}

fn wait_for_quark_reply(field: &Path, timeout: Duration) -> Option<String> {
    let started = Instant::now();
    let mut last_len = 0;
    let mut stable_since = None;
    loop {
        let reply = quark_replies(field);
        let len = std::fs::metadata(field).map(|meta| meta.len()).unwrap_or(0);
        if reply.is_some() {
            if len == last_len {
                let since = stable_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_secs(2) {
                    return reply;
                }
            } else {
                stable_since = None;
            }
        }
        last_len = len;
        if started.elapsed() >= timeout {
            return reply;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

pub fn quark_replies(field: &Path) -> Option<String> {
    let events = wb_hadron::model::read_events_uncached(field);
    let view = wb_hadron::model::project(&events);
    let mut seen_human = false;
    let mut replies = Vec::new();
    for row in view.messages {
        if !row.is_chat() {
            continue;
        }
        if row.from == "human" {
            seen_human = true;
            continue;
        }
        if seen_human && row.from != "gluon" && !row.body.trim().is_empty() {
            replies.push(row.body);
        }
    }
    if replies.is_empty() {
        None
    } else {
        Some(replies.join("\n\n"))
    }
}

fn send_hadron_subagent_message(root: &str, args: &Value) -> Result<String, String> {
    let session_id = arg_str(args, "agent_id")
        .or_else(|| arg_str(args, "agentId"))
        .or_else(|| arg_str(args, "id"))
        .ok_or_else(|| "请提供 agent_id".to_string())?;
    let message = arg_str(args, "message")
        .or_else(|| arg_str(args, "text"))
        .ok_or_else(|| "请提供 message".to_string())?;
    let field = hadron_session_field(root, session_id)?;
    wb_hadron::app::deliver_human_message(&field, message).map_err(|err| format!("{err:#}"))?;
    Ok(format!("已向会话 {session_id} 投递消息"))
}

fn interrupt_hadron_subagent(root: &str, args: &Value) -> Result<String, String> {
    let session_id = arg_str(args, "agent_id")
        .or_else(|| arg_str(args, "agentId"))
        .or_else(|| arg_str(args, "id"))
        .ok_or_else(|| "请提供 agent_id".to_string())?;
    let field = hadron_session_field(root, session_id)?;
    let stopped = wb_hadron::app::deliver_stop_all(&field).map_err(|err| format!("{err:#}"))?;
    Ok(format!("已请求中断会话 {session_id}（{stopped} 个座位）"))
}

fn hadron_session_field(root: &str, session_id: &str) -> Result<PathBuf, String> {
    if session_id.is_empty()
        || session_id == "active"
        || session_id.contains(['/', '\\'])
        || session_id.contains("..")
    {
        return Err("会话 id 无效".into());
    }
    let repo = repo_root_of_workspace(Path::new(root));
    let field = wb_hadron::app::session_field_path(&repo, session_id);
    if field.exists() || field.parent().is_some_and(|dir| dir.is_dir()) {
        Ok(field)
    } else {
        Err(format!("找不到子智能体会话 {session_id}"))
    }
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub fn host_tool_declarations() -> Vec<Value> {
    wb_domain::builtin_host_tools()
        .into_iter()
        .map(|spec| {
            json!({
                "type": "function",
                "function": {
                    "name": spec.name,
                    "description": spec.description,
                    "parameters": spec.parameters
                }
            })
        })
        .collect()
}

pub fn args_object(args: &Value) -> Value {
    if args.is_object() {
        args.clone()
    } else if let Some(text) = args.as_str() {
        serde_json::from_str(text).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    }
}
