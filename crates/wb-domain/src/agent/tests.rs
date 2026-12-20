use super::*;

#[test]
fn gate_readonly_blocks_write() {
    assert_eq!(
        gate_tool(ToolEffect::Write, AgentPermissionMode::Readonly),
        ToolGate::Block
    );
}

#[test]
fn gate_ladder_separates_edit_and_exec() {
    assert_eq!(
        gate_tool(ToolEffect::Write, AgentPermissionMode::Ask),
        ToolGate::Ask
    );
    assert_eq!(
        gate_tool(ToolEffect::Write, AgentPermissionMode::Write),
        ToolGate::Run
    );
    assert_eq!(
        gate_tool(ToolEffect::Exec, AgentPermissionMode::Write),
        ToolGate::Ask
    );
    assert_eq!(
        gate_tool(ToolEffect::Exec, AgentPermissionMode::Auto),
        ToolGate::Ask
    );
    assert_eq!(
        command_allow_key("shell", &serde_json::json!({"command": "git status"})).as_deref(),
        Some("shell:git status")
    );
    assert_eq!(
        gate_tool(ToolEffect::Destructive, AgentPermissionMode::Auto),
        ToolGate::Ask
    );
    assert_eq!(
        gate_tool(ToolEffect::Destructive, AgentPermissionMode::Bypass),
        ToolGate::Run
    );
}

#[test]
fn old_permission_names_still_load() {
    assert_eq!(
        serde_json::from_str::<AgentPermissionMode>(r#""confirm""#).unwrap(),
        AgentPermissionMode::Ask
    );
    assert_eq!(
        serde_json::from_str::<AgentPermissionMode>(r#""session_auto""#).unwrap(),
        AgentPermissionMode::Write
    );
}

fn msg(role: AgentRole, content: &str) -> AgentMessage {
    AgentMessage {
        id: "m".into(),
        thread_id: "t".into(),
        role,
        content: content.into(),
        tool_name: None,
        tool_call_id: None,
        tool_calls_json: None,
        duration_ms: None,
        created_at: 0,
    }
}

/// A user sentence mentioning a failure must never be filed under errors.
#[test]
fn tool_error_ignores_non_tool_roles() {
    assert!(!msg(AgentRole::User, "这里有个错误需要修复").is_tool_error());
    assert!(!msg(AgentRole::Assistant, "操作失败，路径不存在").is_tool_error());
    assert!(!msg(AgentRole::System, "错误：配置缺失").is_tool_error());
}

#[test]
fn tool_error_keeps_failed_tool_results() {
    assert!(msg(AgentRole::Tool, "失败：文件不存在").is_tool_error());
    assert!(msg(AgentRole::Tool, "读取被禁止").is_tool_error());
    // A tool body that does not start with "已" counts as a failure.
    assert!(msg(AgentRole::Tool, "exit 1\nboom").is_tool_error());
}

#[test]
fn tool_error_skips_successful_tool_results() {
    assert!(!msg(AgentRole::Tool, "已写入 3 个文件").is_tool_error());
}
