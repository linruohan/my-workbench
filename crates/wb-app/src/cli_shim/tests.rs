use super::adopt::rewrite_team_cli_programs;
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn absolute_and_cmd_cli_programs_become_bare_shim_names() {
    let mut team = json!({
        "quarks": [
            {
                "id": "cli-claude",
                "transport": "cli",
                "cli": { "program": r"C:\tools\claude.cmd", "prompt": "stdin" }
            },
            {
                "id": "cli-codex",
                "command": { "program": r"D:\npm\codex.exe", "args": [] }
            },
            {
                "id": "acp-claude",
                "transport": "acp",
                "command": { "program": r"C:\tools\claude.exe", "args": [] }
            }
        ]
    });
    let mut recorded = BTreeMap::new();
    assert!(rewrite_team_cli_programs(&mut team, &mut recorded));
    assert_eq!(team["quarks"][0]["cli"]["program"], "claude");
    assert_eq!(team["quarks"][1]["command"]["program"], "codex");
    assert_eq!(
        team["quarks"][2]["command"]["program"],
        r"C:\tools\claude.exe"
    );
    assert!(!rewrite_team_cli_programs(&mut team, &mut recorded));
}

#[test]
fn renamed_cli_binaries_follow_known_vendor_shim() {
    let mut team = json!({
        "quarks": [
            {
                "id": "cli-claude",
                "vendor": "claude",
                "transport": "cli",
                "cli": { "program": r"C:\tools\my-claude.exe", "prompt": "stdin" }
            },
            {
                "id": "cli-custom",
                "vendor": "custom",
                "transport": "cli",
                "cli": { "program": r"C:\tools\my-claude.exe", "prompt": "stdin" }
            }
        ]
    });
    let mut recorded = BTreeMap::new();
    assert!(rewrite_team_cli_programs(&mut team, &mut recorded));
    assert_eq!(team["quarks"][0]["cli"]["program"], "claude");
    assert_eq!(
        team["quarks"][1]["cli"]["program"],
        r"C:\tools\my-claude.exe"
    );
}
