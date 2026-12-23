//! 宿主运行时要用的偏好。由调用方注入，宿主自己不读 `prefs.json`。

use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Default)]
pub struct HostRuntimePrefs {
    pub http_proxy: Option<String>,
    pub voice_engine: Option<String>,
    pub voice_language: Option<String>,
    pub voice_input_device: Option<String>,
}

fn slot() -> &'static Mutex<HostRuntimePrefs> {
    static SLOT: OnceLock<Mutex<HostRuntimePrefs>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(HostRuntimePrefs::default()))
}

pub fn set_host_runtime_prefs(prefs: HostRuntimePrefs) {
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = prefs;
}

pub fn host_runtime_prefs() -> HostRuntimePrefs {
    slot().lock().unwrap_or_else(|e| e.into_inner()).clone()
}
