//! 工具目录落盘与获取调度。

use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;

pub(in crate::tools) struct Sched {
    queue: VecDeque<(String, Lane)>,
    inflight: usize,
    scoop: bool,
    node: bool,
    python: bool,
}

pub(in crate::tools) fn schedule_jobs(jobs: Vec<(String, Lane)>, run: &(dyn Fn(&str) + Sync)) {
    if jobs.is_empty() {
        return;
    }
    let state = Mutex::new(Sched {
        queue: VecDeque::from(jobs),
        inflight: 0,
        scoop: false,
        node: false,
        python: false,
    });
    let cv = Condvar::new();
    thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| worker(&state, &cv, run));
        }
    });
}

pub(in crate::tools) fn worker(state: &Mutex<Sched>, cv: &Condvar, run: &(dyn Fn(&str) + Sync)) {
    loop {
        let job = {
            let mut guard = state.lock().unwrap();
            loop {
                if let Some(pos) = guard
                    .queue
                    .iter()
                    .position(|(_, lane)| lane_free(&guard, *lane))
                {
                    let job = guard.queue.remove(pos).expect("queued job");
                    guard.inflight += 1;
                    mark(&mut guard, job.1, true);
                    break job;
                }
                if guard.queue.is_empty() {
                    return;
                }
                guard = cv.wait(guard).unwrap();
            }
        };
        run(&job.0);
        let mut guard = state.lock().unwrap();
        guard.inflight = guard.inflight.saturating_sub(1);
        mark(&mut guard, job.1, false);
        cv.notify_all();
    }
}

pub(in crate::tools) fn lane_free(sched: &Sched, lane: Lane) -> bool {
    if sched.inflight >= 2 {
        return false;
    }
    match lane {
        Lane::Scoop => !sched.scoop,
        Lane::Node => !sched.node,
        Lane::Python => !sched.python,
        Lane::Free => true,
    }
}

pub(in crate::tools) fn mark(sched: &mut Sched, lane: Lane, busy: bool) {
    match lane {
        Lane::Scoop => sched.scoop = busy,
        Lane::Node => sched.node = busy,
        Lane::Python => sched.python = busy,
        Lane::Free => {}
    }
}

pub(in crate::tools) fn timestamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub(in crate::tools) fn catalog_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub(in crate::tools) fn catalog_file() -> PathBuf {
    tools_directory().join("catalog.json")
}

pub(in crate::tools) fn with_store<T>(f: impl FnOnce(&mut StoredCatalog) -> T) -> T {
    let _guard = catalog_lock().lock().unwrap();
    let mut stored = read_store_unlocked();
    let out = f(&mut stored);
    write_store_unlocked(&stored);
    out
}

pub(in crate::tools) fn read_store_unlocked() -> StoredCatalog {
    let Ok(text) = fs::read_to_string(catalog_file()) else {
        return default_store();
    };
    let mut stored: StoredCatalog = serde_json::from_str(&text).unwrap_or_else(|_| default_store());
    for spec in specs() {
        stored.tools.entry(spec.id.to_string()).or_default();
    }
    stored
}

pub(in crate::tools) fn write_store_unlocked(stored: &StoredCatalog) {
    let path = catalog_file();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(text) = serde_json::to_string_pretty(stored) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, text).is_ok() {
        let _ = fs::remove_file(&path);
        if fs::rename(&tmp, &path).is_err() {
            let _ = fs::write(&path, fs::read(&tmp).unwrap_or_default());
        }
    }
}

pub(in crate::tools) fn catalog_from_store(stored: &StoredCatalog) -> ToolCatalog {
    let rows = specs()
        .iter()
        .map(|spec| {
            let saved = stored.tools.get(spec.id);
            ToolRow {
                id: spec.id,
                name: spec.name,
                description: spec.description,
                category: spec.category,
                availability: saved
                    .map(|tool| parse_availability(&tool.availability))
                    .unwrap_or(ToolAvailability::Missing),
                enabled: saved.map(|tool| tool.enabled).unwrap_or(true),
                location: saved.and_then(|tool| tool.location.clone()),
                version: saved.and_then(|tool| tool.version.clone()),
                message: saved.and_then(|tool| tool.message.clone()),
                busy: saved.is_some_and(|tool| tool.busy),
                fetchable: spec.fetchable(),
                lane_label: spec.lane_label(),
                install_guide: spec.install_guide(),
            }
        })
        .collect();
    ToolCatalog {
        tools_dir: tools_directory().display().to_string(),
        scanned_at: stored.scanned_at.clone(),
        bootstrapped: stored.bootstrapped,
        rows,
    }
}

pub(in crate::tools) fn apply_hit(tool: &mut StoredTool, hit: Hit) {
    let enabled = tool.enabled;
    // A later scan should not forget a failed fetch while the tool is still missing.
    if tool.availability == "failed" && hit.availability == ToolAvailability::Missing {
        tool.enabled = enabled;
        tool.busy = false;
        if hit.location.is_some() {
            tool.location = hit.location;
        }
        if hit.version.is_some() {
            tool.version = hit.version;
        }
        return;
    }
    *tool = StoredTool {
        enabled,
        availability: availability_name(hit.availability).into(),
        location: hit.location,
        version: hit.version,
        message: hit.message,
        busy: false,
    };
}

pub(in crate::tools) fn parse_availability(raw: &str) -> ToolAvailability {
    match raw {
        "installed" => ToolAvailability::Installed,
        "failed" => ToolAvailability::Failed,
        _ => ToolAvailability::Missing,
    }
}

pub(in crate::tools) fn availability_name(kind: ToolAvailability) -> &'static str {
    match kind {
        ToolAvailability::Installed => "installed",
        ToolAvailability::Missing => "missing",
        ToolAvailability::Failed => "failed",
    }
}

pub(in crate::tools) fn default_store() -> StoredCatalog {
    let mut tools = HashMap::new();
    for spec in specs() {
        tools.insert(spec.id.to_string(), StoredTool::default());
    }
    StoredCatalog {
        scanned_at: None,
        bootstrapped: false,
        tools,
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::tools) struct StoredCatalog {
    #[serde(default)]
    pub(in crate::tools) scanned_at: Option<String>,
    #[serde(default)]
    pub(in crate::tools) bootstrapped: bool,
    #[serde(default)]
    pub(in crate::tools) tools: HashMap<String, StoredTool>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::tools) struct StoredTool {
    #[serde(default = "default_enabled")]
    pub(in crate::tools) enabled: bool,
    #[serde(default = "default_missing")]
    pub(in crate::tools) availability: String,
    #[serde(default)]
    pub(in crate::tools) location: Option<String>,
    #[serde(default)]
    pub(in crate::tools) version: Option<String>,
    #[serde(default)]
    pub(in crate::tools) message: Option<String>,
    #[serde(default)]
    pub(in crate::tools) busy: bool,
}

impl Default for StoredTool {
    fn default() -> Self {
        Self {
            enabled: true,
            availability: default_missing(),
            location: None,
            version: None,
            message: None,
            busy: false,
        }
    }
}

pub(in crate::tools) fn default_enabled() -> bool {
    true
}

pub(in crate::tools) fn default_missing() -> String {
    "missing".into()
}
