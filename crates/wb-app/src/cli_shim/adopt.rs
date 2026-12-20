//! 把绝对路径 CLI 座位收成 shim 裸名。

use super::*;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) fn catalogue_team_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".hadron").join("team.json"))
}

pub(super) fn repo_team_path(field: &Path) -> PathBuf {
    for ancestor in field.ancestors() {
        if ancestor.file_name().is_some_and(|name| name == ".hadron") {
            return ancestor.join("team.json");
        }
    }
    field
        .parent()
        .unwrap_or(field)
        .join(".hadron")
        .join("team.json")
}

pub(super) fn adopt_team_file(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(mut value) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let mut recorded = shim_dir()
        .ok()
        .map(|dir| read_real_paths(&dir))
        .unwrap_or_default();
    if !rewrite_team_cli_programs(&mut value, &mut recorded) {
        return;
    }
    if let Ok(dir) = shim_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = write_real_paths(&dir, &recorded);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&value) {
        let _ = std::fs::write(path, bytes);
    }
}

pub(super) fn rewrite_team_cli_programs(
    team: &mut Value,
    recorded: &mut BTreeMap<String, PathBuf>,
) -> bool {
    let Some(quarks) = team.get_mut("quarks").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for seat in quarks {
        if rewrite_seat_cli_program(seat, recorded) {
            changed = true;
        }
    }
    changed
}

pub(super) fn rewrite_seat_cli_program(
    seat: &mut Value,
    recorded: &mut BTreeMap<String, PathBuf>,
) -> bool {
    let transport = seat
        .get("transport")
        .and_then(Value::as_str)
        .unwrap_or("cli");
    if !transport.eq_ignore_ascii_case("cli") {
        return false;
    }
    let vendor_name = seat_vendor_shim_name(seat);
    if let Some(program) = seat
        .pointer("/cli/program")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        return rewrite_program_field(
            seat,
            &["cli", "program"],
            &program,
            vendor_name.as_deref(),
            recorded,
        );
    }
    if let Some(program) = seat
        .pointer("/command/program")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        return rewrite_program_field(
            seat,
            &["command", "program"],
            &program,
            vendor_name.as_deref(),
            recorded,
        );
    }
    false
}

pub(super) fn seat_vendor_shim_name(seat: &Value) -> Option<String> {
    let vendor = seat.get("vendor").and_then(Value::as_str)?;
    let vendor = vendor
        .strip_prefix("cli-")
        .or_else(|| vendor.strip_prefix("acp-"))
        .unwrap_or(vendor)
        .to_ascii_lowercase();
    SHIM_NAMES
        .iter()
        .copied()
        .find(|name| *name == vendor)
        .map(str::to_string)
}

pub(super) fn rewrite_program_field(
    seat: &mut Value,
    path: &[&str],
    program: &str,
    vendor_name: Option<&str>,
    recorded: &mut BTreeMap<String, PathBuf>,
) -> bool {
    let Some(name) = shim_name_of(program).or_else(|| vendor_name.map(str::to_string)) else {
        return false;
    };
    if program == name {
        return false;
    }
    if let Some(real) = resolve_real_program(program) {
        recorded.insert(name.clone(), real);
    }
    let mut cursor = seat;
    for key in &path[..path.len() - 1] {
        let Some(next) = cursor.get_mut(*key) else {
            return false;
        };
        cursor = next;
    }
    if let Some(object) = cursor.as_object_mut() {
        object.insert(path[path.len() - 1].to_string(), Value::String(name));
        return true;
    }
    false
}

pub(super) fn shim_name_of(program: &str) -> Option<String> {
    let stem = Path::new(program)
        .file_stem()
        .and_then(|name| name.to_str())?
        .to_ascii_lowercase();
    SHIM_NAMES
        .iter()
        .copied()
        .find(|name| *name == stem)
        .map(str::to_string)
}

pub(super) fn resolve_real_program(program: &str) -> Option<PathBuf> {
    let path = PathBuf::from(program);
    if path.is_file() {
        return Some(path);
    }
    if path.extension().is_none() {
        for ext in ["exe", "cmd", "bat"] {
            let candidate = path.with_extension(ext);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub(super) fn read_real_paths(dir: &Path) -> BTreeMap<String, PathBuf> {
    let Ok(text) = std::fs::read_to_string(dir.join(REAL_PATHS_FILE)) else {
        return BTreeMap::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) else {
        return BTreeMap::new();
    };
    map.into_iter()
        .filter_map(|(name, value)| value.as_str().map(|path| (name, PathBuf::from(path))))
        .collect()
}

pub(super) fn write_real_paths(
    dir: &Path,
    recorded: &BTreeMap<String, PathBuf>,
) -> anyhow::Result<()> {
    let mut map = Map::new();
    for (name, path) in recorded {
        map.insert(
            name.clone(),
            Value::String(path.to_string_lossy().into_owned()),
        );
    }
    std::fs::write(
        dir.join(REAL_PATHS_FILE),
        serde_json::to_vec_pretty(&Value::Object(map))?,
    )?;
    Ok(())
}
