//! 技能目录遍历。

use super::summary::read_summary;
use super::{MAX_SKILL_DEPTH, MAX_SKILLS, MAX_VISITED_DIRS, SkillEntry};
use std::fs;
use std::path::Path;

pub(super) struct Scan<'a> {
    pub(super) out: &'a mut Vec<SkillEntry>,
    pub(super) root: &'a str,
    pub(super) visited: usize,
}

pub(super) fn walk_skills(dir: &Path, depth: usize, scan: &mut Scan<'_>) {
    if scan.out.len() >= MAX_SKILLS || scan.visited >= MAX_VISITED_DIRS || depth > MAX_SKILL_DEPTH {
        return;
    }
    scan.visited += 1;
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children = Vec::new();
    let mut loose = Vec::new();
    let mut skill_md = None;
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if file_type.is_file() && name.eq_ignore_ascii_case("SKILL.md") {
            skill_md = Some(path);
        } else if file_type.is_dir() {
            if !skip_dir(name) {
                children.push(path);
            }
        } else if depth == 0 && file_type.is_file() && is_loose_skill_file(&path) {
            loose.push(path);
        }
    }
    if let Some(skill_md) = skill_md {
        push_skill(dir, &skill_md, scan);
        return;
    }
    for path in loose {
        push_loose(&path, scan);
    }
    children.sort();
    for child in children {
        walk_skills(&child, depth + 1, scan);
        if scan.out.len() >= MAX_SKILLS || scan.visited >= MAX_VISITED_DIRS {
            break;
        }
    }
}

fn push_skill(dir: &Path, skill_md: &Path, scan: &mut Scan<'_>) {
    if scan.out.len() >= MAX_SKILLS {
        return;
    }
    let name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("skill")
        .to_string();
    scan.out.push(SkillEntry {
        name,
        summary: read_summary(skill_md),
        path: skill_md.display().to_string(),
        root: scan.root.to_string(),
    });
}

fn push_loose(path: &Path, scan: &mut Scan<'_>) {
    if scan.out.len() >= MAX_SKILLS {
        return;
    }
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("skill")
        .to_string();
    scan.out.push(SkillEntry {
        name,
        summary: read_summary(path),
        path: path.display().to_string(),
        root: scan.root.to_string(),
    });
}

fn is_loose_skill_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.eq_ignore_ascii_case("readme.md") || name.eq_ignore_ascii_case("skill.md") {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn skip_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name.to_ascii_lowercase().as_str(),
            "node_modules" | "target" | "dist" | "vendor" | "__pycache__"
        )
}

pub(super) fn sort_skills(skills: &mut [SkillEntry]) {
    skills.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
}
