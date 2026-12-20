//! 探测结果与 Python / Node 上下文。

use super::*;
use crate::shell::which_bin;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(in crate::tools) struct Hit {
    pub(in crate::tools) availability: ToolAvailability,
    pub(in crate::tools) location: Option<String>,
    pub(in crate::tools) version: Option<String>,
    pub(in crate::tools) message: Option<String>,
}

impl Hit {
    pub(in crate::tools) fn installed(path: impl AsRef<Path>, version: Option<String>) -> Self {
        Self {
            availability: ToolAvailability::Installed,
            location: Some(path.as_ref().display().to_string()),
            version,
            message: None,
        }
    }

    pub(in crate::tools) fn missing() -> Self {
        Self {
            availability: ToolAvailability::Missing,
            location: None,
            version: None,
            message: None,
        }
    }

    pub(in crate::tools) fn missing_msg(message: impl Into<String>) -> Self {
        Self {
            availability: ToolAvailability::Missing,
            location: None,
            version: None,
            message: Some(message.into()),
        }
    }

    pub(in crate::tools) fn failed(message: impl Into<String>) -> Self {
        Self {
            availability: ToolAvailability::Failed,
            location: None,
            version: None,
            message: Some(message.into()),
        }
    }
}

pub(in crate::tools) struct ProbeCtx {
    pub(in crate::tools) py: HashMap<String, PathBuf>,
    pub(in crate::tools) node_major: Option<u32>,
    pub(in crate::tools) npm_prefix: Option<PathBuf>,
}

impl ProbeCtx {
    pub(in crate::tools) fn empty() -> Self {
        Self {
            py: HashMap::new(),
            node_major: None,
            npm_prefix: None,
        }
    }

    pub(in crate::tools) fn full() -> Self {
        let mut ctx = Self::empty();
        ctx.fill_python();
        ctx.fill_node();
        ctx
    }

    pub(in crate::tools) fn for_spec(spec: Spec) -> Self {
        let mut ctx = Self::empty();
        match spec.id {
            "matplotlib" | "plotly" | "altair" | "bokeh" | "cairo" => ctx.fill_python(),
            "node" | "mermaid" | "browser-mcp" | "fontwasm" | "playwright" => ctx.fill_node(),
            _ => {}
        }
        ctx
    }

    pub(in crate::tools) fn fill_python(&mut self) {
        let mods = ["matplotlib", "plotly", "altair", "bokeh", "cairo"];
        for python in python_candidates() {
            for (name, ok) in query_python_modules(&python, &mods) {
                if ok {
                    self.py.entry(name).or_insert(python.clone());
                }
            }
        }
    }

    pub(in crate::tools) fn fill_node(&mut self) {
        if let Some(path) = find_tool("node") {
            self.node_major = version_of(&path, &["-v"]).as_deref().and_then(parse_major);
        }
        if which_bin("npm").is_some()
            && let Ok(out) = run_program("npm", &["prefix".into(), "-g".into()])
            && out.code == 0
            && let Some(prefix) = first_line(&out.stdout)
        {
            self.npm_prefix = Some(PathBuf::from(prefix));
        }
    }
}
