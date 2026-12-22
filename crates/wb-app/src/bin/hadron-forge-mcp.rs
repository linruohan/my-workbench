//! hadron 守护进程交给座位的 stdio MCP 启动壳。
//!
//! 在原有 forge 工具之外，再挂上工作台的 `task_*` / `project_*` / `note_*` 等
//! 宿主工具。ACP 座位直接拉起本进程；Claude / Copilot / Codex / OpenCode / Pi
//! 的 CLI 座位经 PATH shim 读到同一份配置。
//! 工作台工具经 `update_store` 改磁盘快照，界面在保存或 tick 时合并回来。
//!
//! ACP 只把名字以 `hadron_forge_` 开头的 MCP 工具当成 forge 调用。`Write` 档会
//! 放行 forge、拒绝其它命令，所以这里列出的宿主工具带 `hadron_forge_wb_` 前缀；
//! 调用时仍接受原来的 `task_create` 这类名字。

#[path = "../host_bridge.rs"]
mod host_bridge;

use hadron_forge::file::{ExternalAccess, ExternalRoot};
use hadron_forge_mcp::tools::ForgeMcpServer;
use host_bridge::dispatch_host_tool_enforcing_mode;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ContentBlock, ListToolsResult, PaginatedRequestParams,
    ServerInfo, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData as McpError, ServerHandler, serve_server};
use serde_json::{Value, json};
use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use wb_domain::{ToolSpec, builtin_host_tools};

/// ACP `Write` 只放行 `hadron_forge_*`。工作台工具加上这段前缀，避免被当成普通命令拒绝。
const HOST_TOOL_MCP_PREFIX: &str = "hadron_forge_wb_";

fn canonical_host_tool_name(name: &str) -> &str {
    name.strip_prefix(HOST_TOOL_MCP_PREFIX).unwrap_or(name)
}

fn mcp_host_tool_name(name: &str) -> String {
    format!("{HOST_TOOL_MCP_PREFIX}{name}")
}

struct WorkbenchForge {
    forge: ForgeMcpServer,
    root: String,
    host_tools: Vec<ToolSpec>,
}

impl WorkbenchForge {
    fn host_tool(&self, name: &str) -> Option<&ToolSpec> {
        let canonical = canonical_host_tool_name(name);
        self.host_tools.iter().find(|tool| tool.name == canonical)
    }
}

impl ServerHandler for WorkbenchForge {
    fn get_info(&self) -> ServerInfo {
        self.forge.get_info()
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        if let Some(spec) = self.host_tool(name) {
            return Some(tool_from_spec(spec));
        }
        self.forge.get_tool(name)
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let mut listed = self.forge.list_tools(request, context).await?;
        listed
            .tools
            .extend(self.host_tools.iter().map(tool_from_spec));
        Ok(listed)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        if let Some(spec) = self.host_tool(request.name.as_ref()) {
            let root = self.root.clone();
            let name = spec.name.clone();
            let args = request
                .arguments
                .clone()
                .map(Value::Object)
                .unwrap_or_else(|| json!({}));
            let outcome = tokio::task::spawn_blocking(move || {
                dispatch_host_tool_enforcing_mode(&root, &name, &args)
            })
            .await
            .unwrap_or_else(|err| Err(format!("工作台工具中断：{err}")));
            return Ok(tool_text(outcome));
        }
        self.forge.call_tool(request, context).await
    }
}

fn tool_from_spec(spec: &ToolSpec) -> Tool {
    let schema = spec.parameters.as_object().cloned().unwrap_or_default();
    Tool::new(
        mcp_host_tool_name(&spec.name),
        spec.description.clone(),
        Arc::new(schema),
    )
}

fn tool_text(outcome: Result<String, String>) -> CallToolResult {
    match outcome {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Err(text) => CallToolResult::error(vec![ContentBlock::text(text)]),
    }
}

fn parse_args(
    args: impl Iterator<Item = String>,
) -> (Vec<String>, Vec<ExternalRoot>, Option<String>) {
    let mut positional = Vec::new();
    let mut external = Vec::new();
    let mut skill = None;
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        if arg == "--skill" {
            skill = args.next();
            continue;
        }
        let access = match arg.as_str() {
            "--external-root" => ExternalAccess::ReadOnly,
            "--external-root-rw" => ExternalAccess::ReadWrite,
            _ => {
                positional.push(arg);
                continue;
            }
        };
        let Some(path) = args.next() else {
            eprintln!("[forge] {arg} needs a directory — ignoring");
            continue;
        };
        match ExternalRoot::new(&path, access) {
            Ok(root) => external.push(root),
            Err(err) => eprintln!("[forge] ignoring external root {path:?}: {err}"),
        }
    }
    (positional, external, skill)
}

fn build_forge(positional: &[String], skill: Option<&str>) -> ForgeMcpServer {
    let root_path = positional
        .first()
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    match (positional.get(1), skill) {
        (Some(nucleus), Some(skill)) => {
            ForgeMcpServer::with_skill(root_path, PathBuf::from(nucleus), skill)
        }
        (Some(nucleus), None) => ForgeMcpServer::with_nucleus(root_path, PathBuf::from(nucleus)),
        (None, Some(skill)) => {
            let nucleus =
                hadron_forge::nucleus::derive_nucleus_root(&root_path).unwrap_or_else(|_| {
                    hadron_forge::file::Root::new(root_path.join(".hadron").join("nucleus"))
                });
            ForgeMcpServer::with_skill(root_path, nucleus.path(), skill)
        }
        (None, None) => ForgeMcpServer::new(root_path),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (positional, external, skill) = parse_args(env::args().skip(1));
    let root = positional
        .first()
        .cloned()
        .or_else(|| {
            env::current_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| ".".to_string());
    let forge = build_forge(&positional, skill.as_deref()).allowing_external(external);
    let server = WorkbenchForge {
        forge,
        root,
        host_tools: builtin_host_tools(),
    };
    let running = serve_server(server, rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use host_bridge::{
        dispatch_host_tool_enforcing_mode, mark_session_live, quark_replies, repo_root_of_workspace,
    };
    use std::fs;
    use wb_domain::now_ms;

    fn temp_repo(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("wb-subagent-{tag}-{}", now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".hadron").join("trees").join("quark")).unwrap();
        dir
    }

    #[test]
    fn mcp_lists_host_tools_with_forge_prefix() {
        assert_eq!(
            mcp_host_tool_name("task_create"),
            "hadron_forge_wb_task_create"
        );
        assert_eq!(
            canonical_host_tool_name("hadron_forge_wb_task_create"),
            "task_create"
        );
        assert_eq!(canonical_host_tool_name("task_create"), "task_create");
        assert!(mcp_host_tool_name("task_create").starts_with("hadron_forge_"));
    }

    #[test]
    fn ask_mode_blocks_host_writes() {
        let repo = temp_repo("gate");
        let err = dispatch_host_tool_enforcing_mode(
            repo.to_str().unwrap(),
            "task_create",
            &json!({ "title": "不该写进去" }),
        )
        .expect_err("默认 Ask 应拦住写工具");
        assert!(err.contains("确认模式"), "{err}");
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn repo_root_walks_out_of_hadron_worktree() {
        let repo = temp_repo("root");
        let worktree = repo.join(".hadron").join("trees").join("quark");
        assert_eq!(repo_root_of_workspace(&worktree), repo);
        assert_eq!(repo_root_of_workspace(&repo), repo);
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn mark_session_live_keeps_legacy_sessions_archived() {
        let repo = temp_repo("live");
        let sessions = repo.join(".hadron").join("sessions");
        fs::create_dir_all(sessions.join("old-session")).unwrap();
        mark_session_live(&sessions, "subagent-1").unwrap();
        let ids: Vec<String> =
            serde_json::from_slice(&fs::read(sessions.join("archived.json")).unwrap()).unwrap();
        assert!(ids.iter().any(|id| id == "old-session"));
        assert!(!ids.iter().any(|id| id == "subagent-1"));
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn quark_replies_collect_chat_after_human() {
        let repo = temp_repo("reply");
        let field = repo
            .join(".hadron")
            .join("sessions")
            .join("subagent-1")
            .join("field.jsonl");
        fs::create_dir_all(field.parent().unwrap()).unwrap();
        wb_hadron::session::rename_session(&field, "子智能体 researcher").unwrap();
        wb_hadron::session::append_chat_message(&field, None, "任务").unwrap();
        wb_hadron::session::append_chat_message(&field, Some("cli-claude"), "查完了").unwrap();
        assert_eq!(quark_replies(&field).as_deref(), Some("查完了"));
        let _ = fs::remove_dir_all(&repo);
    }
}
