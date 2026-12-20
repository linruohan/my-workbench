//! 工具权限门与命令放行键。

use super::{AgentPermissionMode, ToolEffect, ToolGate};

pub fn gate_tool(effect: ToolEffect, mode: AgentPermissionMode) -> ToolGate {
    match mode {
        AgentPermissionMode::Readonly => match effect {
            ToolEffect::None | ToolEffect::Read => ToolGate::Run,
            _ => ToolGate::Block,
        },
        AgentPermissionMode::Ask => match effect {
            ToolEffect::None | ToolEffect::Read => ToolGate::Run,
            _ => ToolGate::Ask,
        },
        AgentPermissionMode::Write => match effect {
            ToolEffect::None | ToolEffect::Read | ToolEffect::Write => ToolGate::Run,
            ToolEffect::Exec | ToolEffect::Destructive => ToolGate::Ask,
        },
        AgentPermissionMode::Auto => match effect {
            ToolEffect::Exec | ToolEffect::Destructive => ToolGate::Ask,
            _ => ToolGate::Run,
        },
        AgentPermissionMode::Bypass => ToolGate::Run,
    }
}

/// Stable key for an exec tool. `Auto` remembers this after the user approves it.
pub fn command_allow_key(name: &str, args: &serde_json::Value) -> Option<String> {
    let command = match name {
        "shell" | "bash" | "pwsh" | "job_start" | "terminal_send" => args
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim(),
        "terminal_open" => "terminal_open",
        _ => return None,
    };
    if command.is_empty() {
        return None;
    }
    let command: String = command.chars().take(120).collect();
    Some(format!("{name}:{command}"))
}
