//! 本机工具获取与安装。

use super::*;
use crate::shell::which_bin;
use std::fs;
use std::path::PathBuf;

pub(in crate::tools) fn needs_fetch(
    fetchable: bool,
    enabled: bool,
    availability: ToolAvailability,
) -> bool {
    fetchable && enabled && availability != ToolAvailability::Installed
}

pub(in crate::tools) fn acquire_one(id: &str) {
    let Some(spec) = specs().iter().copied().find(|spec| spec.id == id) else {
        return;
    };
    let proceed = with_store(|stored| {
        let Some(tool) = stored.tools.get_mut(id) else {
            return false;
        };
        if !tool.enabled || tool.availability == "installed" || !spec.fetchable() {
            tool.busy = false;
            return false;
        }
        tool.busy = true;
        true
    });
    if !proceed {
        return;
    }
    let fetched = run_fetch(spec);
    let hit = probe_spec(&spec, &ProbeCtx::for_spec(spec));
    with_store(|stored| {
        let Some(tool) = stored.tools.get_mut(id) else {
            return;
        };
        if hit.availability == ToolAvailability::Installed {
            apply_hit(tool, hit);
            return;
        }
        let previous_location = tool.location.clone();
        let previous_version = tool.version.clone();
        tool.busy = false;
        tool.availability = "failed".into();
        tool.location = hit.location.or(previous_location);
        tool.version = hit.version.or(previous_version);
        tool.message = Some(match fetched {
            Err(err) => err,
            Ok(()) => hit
                .message
                .unwrap_or_else(|| "获取命令已结束，但本机仍未找到。".into()),
        });
    });
}

pub(in crate::tools) fn run_fetch(spec: Spec) -> Result<(), String> {
    match spec.fetch {
        Fetch::None => Err("这个工具只检查本机，不会自动安装。".into()),
        Fetch::Scoop(pkgs) => scoop_install(pkgs),
        Fetch::Npm(pkg) => npm_install(pkg),
        Fetch::Pip(pkg) => pip_install(pkg),
        Fetch::Playwright => playwright_install(),
        Fetch::Ocr => ocr_fetch(),
        Fetch::FontWasm => fontwasm_fetch(),
        Fetch::Rustup => rustup_install(),
    }
}

pub(in crate::tools) fn scoop_install(pkgs: &[&str]) -> Result<(), String> {
    if which_bin("scoop").is_none() {
        return Err("未找到 Scoop，无法获取。装好 Scoop 后可在详情里重试。".into());
    }
    let mut args = vec!["install".to_string()];
    args.extend(pkgs.iter().map(|pkg| (*pkg).to_string()));
    let out = run_program("scoop", &args)?;
    if out.code != 0 {
        return Err(command_error("scoop", &out));
    }
    Ok(())
}

pub(in crate::tools) fn npm_install(pkg: &str) -> Result<(), String> {
    if which_bin("npm").is_none() {
        return Err("需要 Node.js（含 npm）才能获取。".into());
    }
    let out = run_program(
        "npm",
        &[
            "install".into(),
            "-g".into(),
            "--no-fund".into(),
            "--no-audit".into(),
            pkg.into(),
        ],
    )?;
    if out.code != 0 {
        return Err(command_error("npm", &out));
    }
    Ok(())
}

pub(in crate::tools) fn playwright_install() -> Result<(), String> {
    if which_bin("npx").is_none() {
        return Err("需要 Node.js（npx）才能下载 Playwright 浏览器。".into());
    }
    let out = run_program(
        "npx",
        &[
            "--yes".into(),
            "playwright".into(),
            "install".into(),
            "chromium".into(),
        ],
    )?;
    if out.code != 0 {
        return Err(command_error("npx playwright", &out));
    }
    Ok(())
}

pub(in crate::tools) fn pip_install(pkg: &str) -> Result<(), String> {
    let python = ensure_venv()?;
    if which_bin("uv").is_some() {
        let out = run_program(
            "uv",
            &[
                "pip".into(),
                "install".into(),
                "--python".into(),
                python.display().to_string(),
                pkg.into(),
            ],
        )?;
        if out.code != 0 {
            return Err(command_error("uv pip", &out));
        }
        return Ok(());
    }
    let out = run_program_path(
        &python,
        &[
            "-m".into(),
            "pip".into(),
            "install".into(),
            "--disable-pip-version-check".into(),
            pkg.into(),
        ],
    )?;
    if out.code != 0 {
        return Err(command_error("pip", &out));
    }
    Ok(())
}

pub(in crate::tools) fn ensure_venv() -> Result<PathBuf, String> {
    let root = tools_directory().join("py");
    let python = venv_python(&root);
    if python.is_file() {
        return Ok(python);
    }
    fs::create_dir_all(tools_directory()).map_err(|err| format!("无法创建工具目录：{err}"))?;
    if which_bin("uv").is_some() {
        let out = run_program("uv", &["venv".into(), root.display().to_string()])?;
        if out.code != 0 {
            return Err(command_error("uv venv", &out));
        }
    } else if which_bin("python").is_some() || which_bin("python3").is_some() {
        let program = if which_bin("python").is_some() {
            "python"
        } else {
            "python3"
        };
        let out = run_program(
            program,
            &["-m".into(), "venv".into(), root.display().to_string()],
        )?;
        if out.code != 0 {
            return Err(command_error(program, &out));
        }
    } else {
        return Err("需要 uv 或 Python 才能获取。".into());
    }
    if python.is_file() {
        Ok(python)
    } else {
        Err("虚拟环境已创建，但没有找到 python。".into())
    }
}

pub(in crate::tools) fn fontwasm_fetch() -> Result<(), String> {
    let Some(path) = find_tool("node") else {
        return Err("需要 Node.js 24 或更高版本才能获取 Fontwasm。".into());
    };
    match version_of(&path, &["-v"]).as_deref().and_then(parse_major) {
        Some(major) if major >= 24 => Err("没有可自动下载的 Fontwasm 包。".into()),
        Some(major) => Err(format!("需要 Node.js 24 或更高版本，当前是 {major}。")),
        None => Err("需要 Node.js 24 或更高版本才能获取 Fontwasm。".into()),
    }
}

pub(in crate::tools) fn rustup_install() -> Result<(), String> {
    if which_bin("rustup").is_none() {
        return Err("未找到 rustup，无法获取 Rust。".into());
    }
    let out = run_program(
        "rustup",
        &["toolchain".into(), "install".into(), "stable".into()],
    )?;
    if out.code != 0 {
        return Err(command_error("rustup", &out));
    }
    Ok(())
}

pub(in crate::tools) fn ocr_fetch() -> Result<(), String> {
    match crate::ocr::ocr_ensure_models(true) {
        Ok(status) if status.ready => Ok(()),
        Ok(status) => Err(status
            .message
            .unwrap_or_else(|| format!("仍缺 {}", status.missing.join("、")))),
        Err(err) => Err(err.to_string()),
    }
}
