//! 工作区技能、MCP 与终端工具。

use super::super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "skill_list"
            | "skill_load"
            | "plugin_list"
            | "mcp_list"
            | "mcp_add"
            | "mcp_call"
            | "mcp_remove"
            | "terminal_open"
            | "terminal_send"
            | "terminal_read"
            | "terminal_list"
            | "terminal_close"
            | "terminal_signal"
    )
}

pub(super) fn dispatch(
    _repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "skill_list" => {
            let prefs = load_prefs().unwrap_or_default();
            let skills = active_skills(&prefs.agent);
            let lines: Vec<_> = skills
                .into_iter()
                .map(|s| format!("- {} · {} ({})", s.name, s.summary, s.path))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无已启用技能；请在设置 → 技能中添加技能目录）".into()
            } else {
                lines.join("\n")
            }))
        }
        "skill_load" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 name"))?;
            let prefs = load_prefs().unwrap_or_default();
            let enabled = active_skills(&prefs.agent)
                .iter()
                .any(|skill| skill.name.eq_ignore_ascii_case(name));
            if !enabled {
                let known = list_skills(&prefs.agent.skills_dirs)
                    .iter()
                    .any(|skill| skill.name.eq_ignore_ascii_case(name));
                return Ok(ToolResult::err_text(if known {
                    format!("技能已停用：{name}")
                } else {
                    format!("未找到技能：{name}")
                }));
            }
            let text = load_skill(&prefs.agent.skills_dirs, name)?;
            Ok(ToolResult::ok_text(text))
        }
        "plugin_list" => {
            let prefs = load_prefs().unwrap_or_default();
            let plugins = list_plugins(&prefs.agent.plugins_dirs);
            let lines: Vec<_> = plugins
                .into_iter()
                .map(|p| format!("- {} ({})", p.name, p.path))
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无插件；请在设置中配置 pluginsDirs）".into()
            } else {
                lines.join("\n")
            }))
        }
        "mcp_list" => {
            let prefs = load_prefs().unwrap_or_default();
            let lines: Vec<_> = prefs
                .agent
                .mcp_servers
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let name = v
                        .get("name")
                        .or_else(|| v.get("id"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("mcp");
                    format!("{}. {} · {}", i + 1, name, v)
                })
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（未配置 MCP 服务器）".into()
            } else {
                lines.join("\n")
            }))
        }
        "mcp_add" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if name.is_empty() {
                return Ok(ToolResult::err_text("缺少 name"));
            }
            let mut entry = serde_json::Map::new();
            entry.insert("name".into(), Value::String(name.to_string()));
            if let Some(cmd) = args.get("command").and_then(|v| v.as_str()) {
                entry.insert("command".into(), Value::String(cmd.to_string()));
            }
            if let Some(url) = args.get("url").and_then(|v| v.as_str()) {
                entry.insert("url".into(), Value::String(url.to_string()));
            }
            if let Some(a) = args.get("args") {
                entry.insert("args".into(), a.clone());
            }
            let result = update_prefs(|prefs| {
                if prefs.agent.mcp_servers.iter().any(|v| {
                    v.get("name")
                        .or_else(|| v.get("id"))
                        .and_then(|x| x.as_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                }) {
                    return Ok(ToolResult::err_text(format!("已存在 MCP：{name}")));
                }
                prefs.agent.mcp_servers.push(Value::Object(entry));
                Ok(ToolResult::ok_text(format!(
                    "已添加 MCP 配置 {name}。可用 mcp_call（stdio command 或 HTTP url）"
                )))
            })?;
            Ok(result)
        }
        "mcp_call" => {
            let prefs = load_prefs().unwrap_or_default();
            let wanted = arg_str(args, &["name", "server"]).unwrap_or("");
            let server = prefs.agent.mcp_servers.iter().find(|v| {
                v.get("name")
                    .or_else(|| v.get("id"))
                    .and_then(|x| x.as_str())
                    .is_some_and(|n| wanted.is_empty() || n.eq_ignore_ascii_case(wanted))
            });
            let Some(server) = server else {
                return Ok(ToolResult::err_text("未找到 MCP 配置"));
            };
            let tool = arg_str(args, &["tool", "toolName"]);
            let arguments = args
                .get("arguments")
                .cloned()
                .unwrap_or(serde_json::json!({}));
            let url = server.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let command = server.get("command").and_then(|v| v.as_str()).unwrap_or("");
            if !url.is_empty() && command.is_empty() {
                return match mcp_http_call(url, tool, &arguments, Duration::from_secs(20)) {
                    Ok(text) => Ok(ToolResult::ok_text(text)),
                    Err(e) => Ok(ToolResult::err_text(e.to_string())),
                };
            }
            if command.is_empty() {
                return Ok(ToolResult::err_text(
                    "MCP 配置缺少 command（stdio）或 url（HTTP）",
                ));
            }
            let cmd_args: Vec<String> = server
                .get("args")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            match mcp_stdio_call(
                command,
                &cmd_args,
                tool,
                &arguments,
                Duration::from_secs(20),
            ) {
                Ok(text) => Ok(ToolResult::ok_text(text)),
                Err(e) => Ok(ToolResult::err_text(e.to_string())),
            }
        }
        "mcp_remove" => {
            let result = update_prefs(|prefs| {
                let before = prefs.agent.mcp_servers.len();
                if let Some(idx) = args.get("index").and_then(|v| v.as_u64()) {
                    let i = idx as usize;
                    if i == 0 || i > prefs.agent.mcp_servers.len() {
                        return Ok(ToolResult::err_text("index 无效（从 1 起）"));
                    }
                    prefs.agent.mcp_servers.remove(i - 1);
                } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                    prefs.agent.mcp_servers.retain(|v| {
                        v.get("name")
                            .or_else(|| v.get("id"))
                            .and_then(|x| x.as_str())
                            .map(|n| !n.eq_ignore_ascii_case(name))
                            .unwrap_or(true)
                    });
                } else {
                    return Ok(ToolResult::err_text("需要 index 或 name"));
                }
                if prefs.agent.mcp_servers.len() == before {
                    return Ok(ToolResult::err_text("未找到要删除的 MCP"));
                }
                Ok(ToolResult::ok_text("已删除 MCP 配置"))
            })?;
            Ok(result)
        }
        "terminal_open" => {
            let shell = args.get("shell").and_then(|v| v.as_str()).unwrap_or("");
            let cwd = resolve_agent_cwd(workspace_root);
            let id = global_terminals().open(shell, cwd.as_deref())?;
            Ok(ToolResult::ok_text(format!("已打开终端 {id}")))
        }
        "terminal_send" => {
            let id = args
                .get("terminalId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 terminalId"))?;
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 command"))?;
            if let Some(reason) = shell_command_block_reason(command) {
                return Ok(ToolResult::err_text(reason));
            }
            let buf = global_terminals().send(id, command)?;
            let tail = if buf.len() > 8_000 {
                format!("…\n{}", &buf[buf.len() - 8_000..])
            } else {
                buf
            };
            Ok(ToolResult::ok_text(tail))
        }
        "terminal_read" => {
            let id = args
                .get("terminalId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 terminalId"))?;
            let buf = global_terminals().read(id)?;
            Ok(ToolResult::ok_text(buf))
        }
        "terminal_list" => {
            let lines: Vec<_> = global_terminals()
                .list()
                .into_iter()
                .map(|t| {
                    format!(
                        "- {} [{}] {} · {}",
                        t.id,
                        t.shell,
                        if t.closed { "closed" } else { "open" },
                        t.cwd
                    )
                })
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "（无终端会话）".into()
            } else {
                lines.join("\n")
            }))
        }
        "terminal_close" => {
            let id = args
                .get("terminalId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 terminalId"))?;
            if global_terminals().close(id) {
                Ok(ToolResult::ok_text(format!("已关闭终端 {id}")))
            } else {
                Ok(ToolResult::err_text("终端不存在"))
            }
        }
        "terminal_signal" => {
            let id = args
                .get("terminalId")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("缺少 terminalId"))?;
            let signal = args
                .get("signal")
                .and_then(|v| v.as_str())
                .unwrap_or("SIGINT");
            let msg = global_terminals().signal(id, signal)?;
            Ok(ToolResult::ok_text(msg))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
