//! 知识库仓库的 git 状态与会话 worktree。

use super::*;
use std::process::Command;

pub fn git_branch(root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange {
    pub status: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSnapshot {
    pub branch: String,
    pub changes: Vec<GitChange>,
}

/// Parse `git status --porcelain -b` output.
pub fn parse_git_status(text: &str) -> GitSnapshot {
    let mut branch = String::new();
    let mut changes = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            branch = rest.trim().to_string();
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let status = line[..2].trim().to_string();
        let path = line[3..].trim().to_string();
        if path.is_empty() {
            continue;
        }
        changes.push(GitChange { status, path });
    }
    GitSnapshot { branch, changes }
}

fn git_output(cwd: &Path, args: &[&str]) -> Result<std::process::Output> {
    Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .with_context(|| format!("无法运行 git {}", args.join(" ")))
}

fn git_ok(cwd: &Path, args: &[&str]) -> Result<String> {
    let out = git_output(cwd, args)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!(
            "{}",
            if err.is_empty() {
                format!("git {} 失败", args.join(" "))
            } else {
                err
            }
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn worktree_slug(raw: &str) -> String {
    let mut slug: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    slug.truncate(40);
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "session".into()
    } else {
        slug
    }
}

/// Create or reuse a git worktree under `<repo>/.wb-worktrees/<slug>`.
/// The directory is listed in `.git/info/exclude` so the main tree stays clean.
/// This does not merge or rebase.
pub fn ensure_session_worktree(workspace: &Path, raw_slug: &str) -> Result<PathBuf> {
    let top = git_ok(workspace, &["rev-parse", "--show-toplevel"])
        .map_err(|_| anyhow::anyhow!("当前工作区不是 git 仓库，不能开 worktree"))?;
    let top = PathBuf::from(top);
    let slug = worktree_slug(raw_slug);
    let exclude = top.join(".git").join("info").join("exclude");
    if let Ok(mut text) = fs::read_to_string(&exclude) {
        if !text.contains(".wb-worktrees/") {
            if !text.ends_with('\n') && !text.is_empty() {
                text.push('\n');
            }
            text.push_str(".wb-worktrees/\n");
            let _ = fs::write(&exclude, text);
        }
    }
    let dest = top.join(".wb-worktrees").join(&slug);
    if dest.join(".git").exists() {
        return Ok(dest);
    }
    fs::create_dir_all(top.join(".wb-worktrees"))?;
    let branch = format!("wb/{slug}");
    let dest_arg = dest.display().to_string();
    if git_ok(&top, &["worktree", "add", "-b", &branch, &dest_arg, "HEAD"]).is_err() {
        git_ok(&top, &["worktree", "add", &dest_arg, &branch])?;
    }
    Ok(dest)
}

/// Merge the session worktree's branch into the main checkout's current branch.
/// Refuses unless `worktree` is under `.wb-worktrees`, and refuses when the main
/// checkout has uncommitted changes. Does not delete the worktree.
pub fn merge_session_worktree(worktree: &Path) -> Result<String> {
    let under = worktree
        .components()
        .any(|part| part.as_os_str() == ".wb-worktrees");
    if !under {
        bail!("只能合并 .wb-worktrees 里的会话目录");
    }
    let branch = git_ok(worktree, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch == "HEAD" {
        bail!("会话目录处于分离头指针，不能合并");
    }
    let common = git_ok(
        worktree,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let main = Path::new(&common)
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| anyhow::anyhow!("找不到主工作区"))?;
    if !git_ok(&main, &["status", "--porcelain"])?.is_empty() {
        bail!("主工作区有未提交改动，先处理后再合并");
    }
    let target = git_ok(&main, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if target == branch {
        bail!("主工作区已经在 {branch}");
    }
    let message = git_ok(&main, &["merge", "--ff-only", &branch])?;
    Ok(format!(
        "已将 {branch} 快进合并到 {target}{}",
        if message.is_empty() {
            String::new()
        } else {
            format!("\n{message}")
        }
    ))
}

pub fn git_branches(root: &Path) -> Result<Vec<String>> {
    let text = git_ok(root, &["branch", "--format=%(refname:short)"])?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

pub fn git_remote_branches(root: &Path) -> Result<Vec<String>> {
    let text = git_ok(root, &["branch", "-r", "--format=%(refname:short)"])?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.ends_with("/HEAD"))
        .map(str::to_string)
        .collect())
}

pub fn git_snapshot(root: &Path) -> Option<GitSnapshot> {
    let out = Command::new("git")
        .args(["status", "--porcelain", "-b"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(parse_git_status(&String::from_utf8_lossy(&out.stdout)))
}
