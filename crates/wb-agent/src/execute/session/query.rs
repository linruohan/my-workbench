//! 旧会话检索与事件追踪。

use super::super::*;

pub(super) fn dispatch(
    repo: &mut MemoryWorkbenchRepository,
    name: &str,
    args: &Value,
) -> Result<ToolResult> {
    match name {
        "session_search" => {
            let q = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if q.is_empty() {
                return Ok(ToolResult::err_text("缺少 query"));
            }
            let thread_id = args.get("threadId").and_then(|v| v.as_str());
            let mut hits = Vec::new();
            for m in repo.list_agent_messages() {
                if let Some(tid) = thread_id {
                    if m.thread_id != tid {
                        continue;
                    }
                }
                if m.content.to_lowercase().contains(&q) {
                    let snippet: String = m.content.chars().take(120).collect();
                    hits.push(format!(
                        "- [{}] {} · {}…",
                        format!("{:?}", m.role).to_lowercase(),
                        m.thread_id,
                        snippet.replace('\n', " ")
                    ));
                }
                if hits.len() >= 40 {
                    break;
                }
            }
            Ok(ToolResult::ok_text(if hits.is_empty() {
                "（无匹配消息）".into()
            } else {
                hits.join("\n")
            }))
        }
        "session_trace" => {
            let thread_id = args
                .get("threadId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| repo.list_agent_threads().into_iter().next().map(|t| t.id));
            let Some(tid) = thread_id else {
                return Ok(ToolResult::ok_text("（无会话）"));
            };
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(12)
                .clamp(1, 40) as usize;
            let msgs = repo.messages_for_thread(&tid);
            let start = msgs.len().saturating_sub(limit);
            let lines: Vec<_> = msgs[start..]
                .iter()
                .map(|m| {
                    let snippet: String = m.content.chars().take(100).collect();
                    format!(
                        "- [{}] {}",
                        format!("{:?}", m.role).to_lowercase(),
                        snippet.replace('\n', " ")
                    )
                })
                .collect();
            let body = if lines.is_empty() {
                "（无消息）".to_string()
            } else {
                lines.join("\n")
            };
            Ok(ToolResult::ok_text(format!(
                "会话 {tid} 近 {} 条：\n{body}",
                lines.len()
            )))
        }
        "session_event_search" => {
            let q = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if q.is_empty() {
                return Ok(ToolResult::err_text("缺少 query"));
            }
            let tid = resolve_thread_id(repo, args);
            let Some(tid) = tid else {
                return Ok(ToolResult::ok_text("（无会话）"));
            };
            let before_last_user = args
                .get("beforeLastUser")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let events = thread_events(repo, &tid, before_last_user);
            let mut hits = Vec::new();
            for (seq, m) in events {
                if m.content.to_lowercase().contains(&q)
                    || m.tool_name
                        .as_deref()
                        .is_some_and(|n| n.to_lowercase().contains(&q))
                {
                    let snippet: String = m.content.chars().take(100).collect();
                    hits.push(format!(
                        "#{seq} [{}] {}",
                        format!("{:?}", m.role).to_lowercase(),
                        snippet.replace('\n', " ")
                    ));
                }
                if hits.len() >= 40 {
                    break;
                }
            }
            Ok(ToolResult::ok_text(if hits.is_empty() {
                "（无匹配事件）".into()
            } else {
                hits.join("\n")
            }))
        }
        "session_event_read" => {
            let tid = resolve_thread_id(repo, args);
            let Some(tid) = tid else {
                return Ok(ToolResult::ok_text("（无会话）"));
            };
            let seq = args.get("seq").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if seq == 0 {
                return Ok(ToolResult::err_text("缺少 seq（从 1 起）"));
            }
            let neighbors = args
                .get("neighbors")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                .clamp(0, 5) as usize;
            let events = thread_events(repo, &tid, false);
            let Some((_, target)) = events.iter().find(|(s, _)| *s == seq) else {
                return Ok(ToolResult::err_text(format!(
                    "seq={seq} 不存在（共 {} 条）",
                    events.len()
                )));
            };
            let mut lines = vec![format_event(seq, target)];
            if neighbors > 0 {
                let start = seq.saturating_sub(neighbors).max(1);
                let end = (seq + neighbors).min(events.len());
                for (s, m) in &events {
                    if *s >= start && *s <= end && *s != seq {
                        lines.push(format_event(*s, m));
                    }
                }
                lines.sort_by(|a, b| {
                    let sa = a
                        .strip_prefix('#')
                        .and_then(|x| x.split_whitespace().next());
                    let sb = b
                        .strip_prefix('#')
                        .and_then(|x| x.split_whitespace().next());
                    sa.cmp(&sb)
                });
            }
            Ok(ToolResult::ok_text(lines.join("\n\n")))
        }
        "session_event_trace" => {
            let tid = resolve_thread_id(repo, args);
            let Some(tid) = tid else {
                return Ok(ToolResult::ok_text("（无会话）"));
            };
            let events = thread_events(repo, &tid, false);
            if events.is_empty() {
                return Ok(ToolResult::ok_text("（无事件）"));
            }
            let seq = args
                .get("seq")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or_else(|| events.last().map(|(s, _)| *s).unwrap_or(1));
            let window = args
                .get("window")
                .and_then(|v| v.as_u64())
                .unwrap_or(2)
                .clamp(1, 8) as usize;
            let Some((_, center)) = events.iter().find(|(s, _)| *s == seq) else {
                return Ok(ToolResult::err_text(format!("seq={seq} 不存在")));
            };
            let start = seq.saturating_sub(window).max(1);
            let end = (seq + window).min(events.len());
            let mut lines: Vec<_> = events
                .iter()
                .filter(|(s, _)| *s >= start && *s <= end)
                .map(|(s, m)| format_event(*s, m))
                .collect();
            if let Some(ref call_id) = center.tool_call_id {
                let related: Vec<_> = events
                    .iter()
                    .filter(|(s, m)| {
                        *s != seq
                            && (m.tool_call_id.as_deref() == Some(call_id.as_str())
                                || m.content.contains(call_id.as_str()))
                    })
                    .map(|(s, m)| format_event(*s, m))
                    .collect();
                if !related.is_empty() {
                    lines.push("--- 同 toolCallId ---".into());
                    lines.extend(related);
                }
            }
            Ok(ToolResult::ok_text(lines.join("\n\n")))
        }
        other => Ok(ToolResult::err_text(format!("未知工具: {other}"))),
    }
}
