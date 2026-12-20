//! 本机工具路径查找。

use super::*;
use crate::shell::which_bin;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(in crate::tools) fn find_first(names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|name| find_tool(name))
}

pub(in crate::tools) fn find_tool(name: &str) -> Option<PathBuf> {
    if let Some(found) = which_bin(name) {
        let path = PathBuf::from(found);
        if path.exists() {
            return Some(path);
        }
    }
    known_locations(name)
        .into_iter()
        .find(|path| path.is_file())
}

pub(in crate::tools) fn known_locations(name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    out.push(tools_directory().join("bin").join(exe_name(name)));
    if let Some(home) = dirs::home_dir() {
        out.push(home.join("scoop").join("shims").join(exe_name(name)));
    }
    match name {
        "inkscape" => {
            for root in program_dirs() {
                out.push(root.join("Inkscape").join("bin").join("inkscape.exe"));
            }
        }
        "ISCC" | "iscc" => {
            for root in program_dirs() {
                out.push(root.join("Inno Setup 6").join("ISCC.exe"));
            }
        }
        "makensis" => {
            for root in program_dirs() {
                out.push(root.join("NSIS").join("makensis.exe"));
                out.push(root.join("NSIS").join("Bin").join("makensis.exe"));
            }
        }
        "llvm-readelf" | "readelf" => {
            for root in program_dirs() {
                out.push(root.join("LLVM").join("bin").join("llvm-readelf.exe"));
                out.push(root.join("LLVM").join("bin").join("readelf.exe"));
            }
        }
        "ssh" => out.push(PathBuf::from(r"C:\Windows\System32\OpenSSH\ssh.exe")),
        "sshfs" => {
            for root in program_dirs() {
                out.push(root.join("SSHFS-Win").join("bin").join("sshfs.exe"));
            }
        }
        _ => {}
    }
    out
}

pub(in crate::tools) fn scoop_app(name: &str) -> Option<PathBuf> {
    let dir = dirs::home_dir()?
        .join("scoop")
        .join("apps")
        .join(name)
        .join("current");
    dir.is_dir().then_some(dir)
}

pub(in crate::tools) fn program_dirs() -> Vec<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

pub(in crate::tools) fn exe_name(name: &str) -> String {
    if cfg!(windows) && !name.contains('.') {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub(in crate::tools) fn python_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(path) = find_tool("python").or_else(|| find_tool("python3")) {
        out.push(path);
    }
    let venv = venv_python(&tools_directory().join("py"));
    if venv.is_file() && out.iter().all(|path| path != &venv) {
        out.push(venv);
    }
    out
}

pub(in crate::tools) fn venv_python(root: &Path) -> PathBuf {
    if cfg!(windows) {
        root.join("Scripts").join("python.exe")
    } else {
        root.join("bin").join("python")
    }
}

pub(in crate::tools) fn query_python_modules(
    python: &Path,
    mods: &[&str],
) -> HashMap<String, bool> {
    let list = mods
        .iter()
        .map(|module| format!("'{module}'"))
        .collect::<Vec<_>>()
        .join(",");
    let code = format!(
        "import importlib.util\nmods=[{list}]\nfor m in mods:\n    print(m + ('\\t1' if importlib.util.find_spec(m) else '\\t0'))\n"
    );
    let mut map = HashMap::new();
    let Ok(out) = run_program_path(python, &["-c".into(), code]) else {
        return map;
    };
    for line in out.stdout.lines() {
        let mut parts = line.split('\t');
        if let (Some(name), Some(flag)) = (parts.next(), parts.next()) {
            map.insert(name.to_string(), flag.trim() == "1");
        }
    }
    map
}
