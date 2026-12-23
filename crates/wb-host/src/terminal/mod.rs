//! Interactive terminal sessions backed by portable-pty (Windows ConPTY / Unix PTY).

use portable_pty::{Child, MasterPty, SlavePty};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

const OUTPUT_LIMIT: usize = 400_000;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalInfo {
    pub id: String,
    pub shell: String,
    pub cwd: String,
    pub closed: bool,
}

struct TerminalSession {
    shell: String,
    cwd: PathBuf,
    buffer: Arc<Mutex<String>>,
    writer: Option<Arc<Mutex<Box<dyn Write + Send>>>>,
    child: Option<Box<dyn Child + Send>>,
    master: Option<Box<dyn MasterPty + Send>>,
    slave: Option<Box<dyn SlavePty + Send>>,
    closed: bool,
}

#[derive(Default)]
pub struct TerminalRegistry {
    inner: Mutex<std::collections::HashMap<String, TerminalSession>>,
}

mod cwd;
mod io;
mod open;
mod ops;
mod shell;

pub use cwd::*;

static GLOBAL_TERMINALS: OnceLock<TerminalRegistry> = OnceLock::new();

pub fn global_terminals() -> &'static TerminalRegistry {
    GLOBAL_TERMINALS.get_or_init(TerminalRegistry::default)
}

#[cfg(test)]
mod tests;
