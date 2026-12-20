//! Discover skills / plugins / MCP entries from prefs paths.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use wb_domain::AgentPrefs;

pub(super) const MAX_SKILL_DEPTH: usize = 5;
pub(super) const MAX_SKILLS: usize = 400;
pub(super) const MAX_VISITED_DIRS: usize = 2_000;
pub(super) const SUMMARY_CHARS: usize = 160;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillEntry {
    pub name: String,
    pub path: String,
    pub summary: String,
    /// Skills directory this entry was discovered under.
    #[serde(default)]
    pub root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    pub name: String,
    pub path: String,
}

pub fn list_skills(dirs: &[String]) -> Vec<SkillEntry> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for dir in dirs {
        for skill in list_skills_in(dir) {
            if seen.insert(path_key(&skill.path)) {
                out.push(skill);
            }
        }
    }
    scan::sort_skills(&mut out);
    out
}

/// Skills contained in one directory: the directory itself when it has
/// `SKILL.md`, otherwise nested packages and loose markdown at the top level.
pub fn list_skills_in(dir: &str) -> Vec<SkillEntry> {
    let mut out = Vec::new();
    let root = Path::new(dir);
    if root.is_dir() {
        let mut scan = scan::Scan {
            out: &mut out,
            root: dir,
            visited: 0,
        };
        scan::walk_skills(root, 0, &mut scan);
    }
    scan::sort_skills(&mut out);
    out
}

/// Skills whose directory and the skill itself are switched on.
pub fn active_skills(agent: &AgentPrefs) -> Vec<SkillEntry> {
    list_skills(&agent.skills_dirs)
        .into_iter()
        .filter(|skill| skill_is_active(skill, agent))
        .collect()
}

pub fn skill_is_active(skill: &SkillEntry, agent: &AgentPrefs) -> bool {
    !agent
        .disabled_skill_dirs
        .iter()
        .any(|dir| paths_equal(dir, &skill.root))
        && !agent
            .disabled_skills
            .iter()
            .any(|path| paths_equal(path, &skill.path))
}

pub fn paths_equal(a: &str, b: &str) -> bool {
    let a = normalize_path(a);
    let b = normalize_path(b);
    #[cfg(windows)]
    {
        a.eq_ignore_ascii_case(&b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

/// `path` is `dir` or a file/folder inside it.
pub fn path_is_within(path: &str, dir: &str) -> bool {
    if paths_equal(path, dir) {
        return true;
    }
    let path = normalize_path(path);
    let dir = normalize_path(dir);
    let prefix = format!("{dir}{}", std::path::MAIN_SEPARATOR);
    #[cfg(windows)]
    {
        path.to_ascii_lowercase()
            .starts_with(&prefix.to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        path.starts_with(&prefix)
    }
}

pub fn load_skill(dirs: &[String], name: &str) -> Result<String> {
    let name = name.trim();
    for skill in list_skills(dirs) {
        if skill.name.eq_ignore_ascii_case(name) {
            return Ok(fs::read_to_string(&skill.path)?);
        }
    }
    anyhow::bail!("未找到技能：{name}");
}

pub fn list_plugins(dirs: &[String]) -> Vec<PluginEntry> {
    let mut out = Vec::new();
    for dir in dirs {
        let root = Path::new(dir);
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("plugin")
                    .to_string();
                out.push(PluginEntry {
                    name,
                    path: path.display().to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub(super) fn path_key(path: &str) -> String {
    let path = normalize_path(path);
    #[cfg(windows)]
    {
        path.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        path
    }
}

pub(super) fn normalize_path(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch == '\\' || ch == '/' {
            if !out.ends_with(std::path::MAIN_SEPARATOR) {
                out.push(std::path::MAIN_SEPARATOR);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

mod scan;
pub(in crate::catalog) mod summary;
#[cfg(test)]
mod tests;
