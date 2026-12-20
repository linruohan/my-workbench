//! `settings` 工具族。

use super::*;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "ui_open"
            | "search"
            | "settings_get"
            | "settings_set"
            | "settings_patch"
            | "host_tool_list"
            | "host_tool_run"
            | "hook_list"
    )
}

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
    workspace_root: Option<&str>,
) -> Result<ToolResult> {
    match name {
        "ui_open" => {
            let view = args
                .get("view")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let normalized = match view.as_str() {
                "today" | "今日" => Some("today"),
                "inbox" | "收件箱" => Some("inbox"),
                "done" | "已完成" => Some("done"),
                "planner" | "计划" => Some("planner"),
                "timed" | "定时" | "定时任务" => Some("timed"),
                "projects" | "项目" => Some("projects"),
                "knowledge" | "知识库" | "kb" => Some("knowledge"),
                "agent" => Some("agent"),
                "settings" | "设置" => Some("settings"),
                _ => None,
            };
            match normalized {
                Some(v) => Ok(ToolResult {
                    ok: true,
                    content: format!("已打开视图：{v}"),
                    open_view: Some(v.into()),
                }),
                None => Ok(ToolResult::err_text(format!(
                    "未知视图：{view}（可用 today/inbox/done/planner/timed/projects/knowledge/agent/settings）"
                ))),
            }
        }
        "search" => {
            let q = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if q.is_empty() {
                return Ok(ToolResult::err_text("缺少 query"));
            }
            let mut hits = Vec::new();
            for t in repo.list_tasks() {
                if t.title.to_lowercase().contains(&q) || t.notes.to_lowercase().contains(&q) {
                    hits.push(format!(
                        "task · {} · {}{}",
                        t.id,
                        t.title,
                        if t.is_done { " [done]" } else { "" }
                    ));
                }
            }
            for n in repo.list_notes() {
                if n.title.to_lowercase().contains(&q) || n.body_md.to_lowercase().contains(&q) {
                    hits.push(format!("note · {} · {}", n.id, n.title));
                }
            }
            for p in repo.list_projects() {
                if p.title.to_lowercase().contains(&q) {
                    hits.push(format!("project · {} · {}", p.id, p.title));
                }
            }
            for t in repo.list_tags() {
                if t.title.to_lowercase().contains(&q) {
                    hits.push(format!("tag · {} · {}", t.id, t.title));
                }
            }
            hits.truncate(40);
            Ok(ToolResult::ok_text(if hits.is_empty() {
                "（无匹配）".into()
            } else {
                hits.join("\n")
            }))
        }
        "settings_get" => {
            let key = args
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let prefs = load_prefs().unwrap_or_default();
            let value = match key {
                "themeMode" => Some(
                    match prefs.theme_mode {
                        wb_domain::ThemeModePref::Light => "light",
                        wb_domain::ThemeModePref::Dark => "dark",
                        wb_domain::ThemeModePref::System => "system",
                    }
                    .into(),
                ),
                "systemNotifications" => Some(prefs.system_notifications.to_string()),
                "httpProxy" => Some(prefs.http_proxy.clone().unwrap_or_default()),
                "defaultModelRef" => Some(
                    prefs
                        .agent
                        .default_model_ref
                        .clone()
                        .unwrap_or_else(|| wb_domain::BUILTIN_MODEL_REF.to_string()),
                ),
                "personality" => Some(prefs.agent.personality.clone().unwrap_or_default()),
                "skillsDirs" => Some(prefs.agent.skills_dirs.join(";")),
                "pluginsDirs" => Some(prefs.agent.plugins_dirs.join(";")),
                "" => None,
                other => {
                    return Ok(ToolResult::err_text(format!(
                        "不支持的设置键：{other}（白名单：themeMode/systemNotifications/httpProxy/defaultModelRef/personality/skillsDirs/pluginsDirs）"
                    )));
                }
            };
            match value {
                Some(v) => Ok(ToolResult::ok_text(format!("{key} = {v}"))),
                None => Ok(ToolResult::err_text("缺少 key")),
            }
        }
        "settings_set" | "settings_patch" => {
            let key = args
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let raw = args.get("value").cloned().unwrap_or(Value::Null);
            let as_str = || {
                raw.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| {
                        if raw.is_null() {
                            Some(String::new())
                        } else {
                            Some(raw.to_string().trim_matches('"').to_string())
                        }
                    })
                    .unwrap_or_default()
            };
            let split_dirs = |s: &str| -> Vec<String> {
                s.split([';', ','])
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|x| x.to_string())
                    .collect()
            };
            if key.is_empty() {
                return Ok(ToolResult::err_text("缺少 key"));
            }
            let result = update_prefs(|prefs| {
                match key {
                    "themeMode" => {
                        let Some(mode) = wb_domain::ThemeModePref::parse(&as_str()) else {
                            return Ok(ToolResult::err_text("themeMode 仅支持 light/dark/system"));
                        };
                        prefs.theme_mode = mode;
                    }
                    "systemNotifications" => {
                        let on = raw.as_bool().unwrap_or_else(|| {
                            matches!(
                                as_str().to_lowercase().as_str(),
                                "1" | "true" | "yes" | "on"
                            )
                        });
                        prefs.system_notifications = on;
                    }
                    "httpProxy" => {
                        let v = as_str();
                        prefs.http_proxy = if v.trim().is_empty() {
                            None
                        } else {
                            Some(v.trim().to_string())
                        };
                    }
                    "defaultModelRef" => {
                        let v = as_str();
                        prefs.agent.default_model_ref = if v.trim().is_empty() {
                            None
                        } else {
                            Some(v.trim().to_string())
                        };
                    }
                    "personality" => {
                        let v = as_str();
                        prefs.agent.personality = if v.trim().is_empty() {
                            None
                        } else {
                            Some(v.trim().to_string())
                        };
                    }
                    "skillsDirs" => {
                        prefs.agent.skills_dirs = split_dirs(&as_str());
                        let kept = prefs.agent.skills_dirs.clone();
                        prefs
                            .agent
                            .disabled_skill_dirs
                            .retain(|dir| kept.iter().any(|kept_dir| paths_equal(kept_dir, dir)));
                        prefs
                            .agent
                            .disabled_skills
                            .retain(|path| kept.iter().any(|dir| path_is_within(path, dir)));
                    }
                    "pluginsDirs" => prefs.agent.plugins_dirs = split_dirs(&as_str()),
                    other => {
                        return Ok(ToolResult::err_text(format!(
                            "不支持写入：{other}（白名单同上）"
                        )));
                    }
                }
                Ok(ToolResult::ok_text(format!("已更新 {key}")))
            })?;
            Ok(result)
        }
        "host_tool_list" => {
            let lines: Vec<_> = all_tools()
                .into_iter()
                .map(|t| {
                    format!(
                        "- {} [{}]",
                        t.name,
                        format!("{:?}", t.effect).to_lowercase()
                    )
                })
                .collect();
            Ok(ToolResult::ok_text(format!(
                "{}\n\n{}",
                lines.join("\n"),
                managed_tools_brief()
            )))
        }
        "host_tool_run" => match run_host_tool(args, workspace_root) {
            Ok(text) => Ok(ToolResult::ok_text(text)),
            Err(msg) => Ok(ToolResult::err_text(msg)),
        },
        "hook_list" => {
            let prefs = load_prefs().unwrap_or_default();
            let lines: Vec<_> = prefs
                .agent
                .hooks
                .iter()
                .filter(|h| h.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true))
                .map(|h| {
                    let event = h.get("event").and_then(|v| v.as_str()).unwrap_or("event");
                    let title = h.get("title").and_then(|v| v.as_str()).unwrap_or("");
                    format!("- {event} · {title}")
                })
                .collect();
            Ok(ToolResult::ok_text(if lines.is_empty() {
                "还没有钩子".into()
            } else {
                format!("有 {} 个钩子\n{}", lines.len(), lines.join("\n"))
            }))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
