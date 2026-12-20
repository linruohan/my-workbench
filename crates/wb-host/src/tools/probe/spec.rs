//! 按工具清单探测本机是否已安装。

use super::*;
use crate::shell::which_bin;
use std::fs;
use std::path::{Path, PathBuf};

pub(in crate::tools) fn probe_spec(spec: &Spec, ctx: &ProbeCtx) -> Hit {
    match spec.id {
        "uv" => probe_any(&["uv"], &["--version"]),
        "node" => probe_node(),
        "git" => probe_any(&["git"], &["--version"]),
        "ripgrep" => probe_any(&["rg"], &["--version"]),
        "chromium" => probe_chromium(),
        "playwright" => probe_playwright(),
        "browser-mcp" => probe_npm_or_bin(ctx, "@playwright/mcp", &["playwright-mcp"]),
        "poppler" => probe_poppler(),
        "cairo" => probe_cairo(ctx),
        "mermaid" => probe_npm_or_bin(ctx, "@mermaid-js/mermaid-cli", &["mmdc"]),
        "fontwasm" => probe_fontwasm(ctx),
        "pp-ocr" => probe_ocr(),
        "inkscape" => probe_any(&["inkscape"], &["--version"]),
        "ffmpeg" => probe_any(&["ffmpeg"], &["-version"]),
        "openssh" => probe_any(&["ssh"], &["-V"]),
        "sshfs" => probe_any(&["sshfs"], &[]),
        "go" => probe_any(&["go"], &["version"]),
        "java-maven" => probe_all(&["java", "mvn"], &["-version"]),
        "rust" => probe_all(&["rustc", "cargo"], &["--version"]),
        "ruby" => probe_any(&["ruby"], &["-v"]),
        "php" => probe_any(&["php"], &["-v"]),
        "dotnet" => probe_any(&["dotnet"], &["--version"]),
        "redis" => probe_any(&["redis-server", "redis-cli"], &["--version"]),
        "nsis" => probe_any(&["makensis"], &[]),
        "inno" => probe_any(&["ISCC", "iscc"], &[]),
        "readelf" => probe_any(&["readelf", "llvm-readelf"], &["--version"]),
        "matplotlib" => probe_python(ctx, "matplotlib"),
        "plotly" => probe_python(ctx, "plotly"),
        "altair" => probe_python(ctx, "altair"),
        "bokeh" => probe_python(ctx, "bokeh"),
        _ => Hit::missing(),
    }
}

pub(in crate::tools) fn probe_any(names: &[&str], version_args: &[&str]) -> Hit {
    let Some(path) = find_first(names) else {
        return Hit::missing();
    };
    Hit::installed(&path, version_of(&path, version_args))
}

pub(in crate::tools) fn probe_all(names: &[&str], version_args: &[&str]) -> Hit {
    let found: Vec<_> = names
        .iter()
        .filter_map(|name| find_tool(name).map(|path| (*name, path)))
        .collect();
    if found.len() == names.len() {
        return Hit::installed(&found[0].1, version_of(&found[0].1, version_args));
    }
    if found.is_empty() {
        return Hit::missing();
    }
    let have = found
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join("、");
    let lack = names
        .iter()
        .copied()
        .filter(|name| found.iter().all(|(have, _)| have != name))
        .collect::<Vec<_>>()
        .join("、");
    Hit {
        availability: ToolAvailability::Missing,
        location: Some(found[0].1.display().to_string()),
        version: None,
        message: Some(format!("已找到 {have}，还缺 {lack}")),
    }
}

pub(in crate::tools) fn probe_node() -> Hit {
    let Some(path) = find_tool("node") else {
        return Hit::missing();
    };
    let version = version_of(&path, &["-v"]);
    let mut hit = Hit::installed(&path, version);
    if let Some(parent) = path.parent() {
        let npm = parent.join(exe_name("npm"));
        let npm_cmd = parent.join("npm.cmd");
        if !npm.is_file() && !npm_cmd.is_file() && which_bin("npm").is_none() {
            hit.message = Some("已找到 Node.js，同目录没有 npm。".into());
        }
    }
    hit
}

pub(in crate::tools) fn probe_chromium() -> Hit {
    if let Some(path) = find_tool("chromium") {
        return Hit::installed(path, None);
    }
    if let Some(home) = dirs::home_dir() {
        let scooped = home
            .join("scoop")
            .join("apps")
            .join("chromium")
            .join("current")
            .join("chrome.exe");
        if scooped.is_file() {
            return Hit::installed(scooped, None);
        }
    }
    let bundled = tools_directory().join("chromium").join("chrome.exe");
    if bundled.is_file() {
        Hit::installed(bundled, None)
    } else {
        Hit::missing()
    }
}

pub(in crate::tools) fn probe_playwright() -> Hit {
    if let Some(dir) = playwright_dir() {
        return Hit::installed(dir, None);
    }
    Hit::missing()
}

pub(in crate::tools) fn probe_npm_or_bin(ctx: &ProbeCtx, pkg: &str, bins: &[&str]) -> Hit {
    if let Some(path) = find_first(bins) {
        return Hit::installed(path, None);
    }
    if npm_installed(ctx, pkg) {
        return Hit::installed(
            ctx.npm_prefix.clone().unwrap_or_else(|| PathBuf::from(pkg)),
            None,
        );
    }
    Hit::missing()
}

pub(in crate::tools) fn probe_poppler() -> Hit {
    if let Some(path) = find_first(&["pdftotext", "pdfinfo", "pdftoppm"]) {
        return Hit::installed(path, None);
    }
    if let Some(dir) = scoop_app("poppler") {
        return Hit::installed(dir, None);
    }
    Hit::missing()
}

pub(in crate::tools) fn probe_cairo(ctx: &ProbeCtx) -> Hit {
    if let Some(path) = ctx.py.get("cairo") {
        return Hit::installed(path, None);
    }
    if let Some(dir) = scoop_app("cairo") {
        return Hit::installed(dir, None);
    }
    Hit::missing()
}

pub(in crate::tools) fn probe_fontwasm(ctx: &ProbeCtx) -> Hit {
    let marker = tools_directory().join("fontwasm");
    if marker.is_dir() && ctx.node_major.is_some_and(|major| major >= 24) {
        return Hit::installed(marker, ctx.node_major.map(|major| format!("node {major}")));
    }
    Hit::missing()
}

pub(in crate::tools) fn probe_ocr() -> Hit {
    match crate::ocr::ocr_status() {
        Ok(status) if status.ready => Hit::installed(PathBuf::from(status.model_dir), None),
        Ok(status) => Hit::missing_msg(
            status
                .message
                .unwrap_or_else(|| format!("缺少 {} 个模型文件", status.missing.len())),
        ),
        Err(err) => Hit::failed(err.to_string()),
    }
}

pub(in crate::tools) fn probe_python(ctx: &ProbeCtx, module: &str) -> Hit {
    ctx.py
        .get(module)
        .map(|path| Hit::installed(path, None))
        .unwrap_or_else(Hit::missing)
}

pub(in crate::tools) fn playwright_dir() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    [
        home.join("AppData").join("Local").join("ms-playwright"),
        home.join(".cache").join("ms-playwright"),
    ]
    .into_iter()
    .find(|dir| has_chromium_dir(dir))
}

pub(in crate::tools) fn has_chromium_dir(dir: &Path) -> bool {
    fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("chromium")
        })
}

pub(in crate::tools) fn npm_installed(ctx: &ProbeCtx, pkg: &str) -> bool {
    ctx.npm_prefix
        .as_ref()
        .is_some_and(|prefix| prefix.join("node_modules").join(pkg).is_dir())
}
