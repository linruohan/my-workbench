//! Local tool catalog for the settings page.
//!
//! The first visit scans the machine, then tries to fetch tools that are still
//! missing. Later visits read `tools/catalog.json`. Fetches run two at a time,
//! and tools that share Scoop, Node, or Python wait for that lane to free.

use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCategory {
    Runtime,
    Browser,
    Docs,
    Remote,
    Language,
    Package,
    Chart,
}

impl ToolCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Runtime => "基础运行时",
            Self::Browser => "浏览器",
            Self::Docs => "文档与图片",
            Self::Remote => "远程开发",
            Self::Language => "语言工具",
            Self::Package => "打包工具",
            Self::Chart => "图表",
        }
    }

    pub fn all() -> [Self; 7] {
        [
            Self::Runtime,
            Self::Browser,
            Self::Docs,
            Self::Remote,
            Self::Language,
            Self::Package,
            Self::Chart,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolAvailability {
    Installed,
    Missing,
    Failed,
}

#[derive(Debug, Clone)]
pub struct ToolRow {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub category: ToolCategory,
    pub availability: ToolAvailability,
    pub enabled: bool,
    pub location: Option<String>,
    pub version: Option<String>,
    pub message: Option<String>,
    pub busy: bool,
    pub fetchable: bool,
    pub lane_label: &'static str,
    pub install_guide: String,
}

#[derive(Debug, Clone)]
pub struct ToolCatalog {
    pub tools_dir: String,
    pub scanned_at: Option<String>,
    pub bootstrapped: bool,
    pub rows: Vec<ToolRow>,
}

impl ToolCatalog {
    pub fn available_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.availability == ToolAvailability::Installed)
            .count()
    }

    pub fn row(&self, id: &str) -> Option<&ToolRow> {
        self.rows.iter().find(|row| row.id == id)
    }
}

pub fn tools_directory() -> PathBuf {
    wb_store::resolve_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("tools")
}

pub fn read_tool_catalog() -> ToolCatalog {
    let _guard = catalog_lock().lock().unwrap();
    catalog_from_store(&read_store_unlocked())
}

pub fn scan_tool_catalog() -> ToolCatalog {
    // A rescan must observe the current machine, not what startup saw.
    crate::shell::which_bin_cache_clear();
    let _ = fs::create_dir_all(tools_directory());
    let ctx = ProbeCtx::full();
    let hits: Vec<(String, Hit)> = specs()
        .iter()
        .map(|spec| (spec.id.to_string(), probe_spec(spec, &ctx)))
        .collect();
    with_store(|stored| {
        stored.scanned_at = Some(timestamp());
        for (id, hit) in hits {
            let tool = stored.tools.entry(id).or_default();
            apply_hit(tool, hit);
        }
    });
    read_tool_catalog()
}

pub fn set_tool_enabled(id: &str, enabled: bool) {
    if specs().iter().all(|spec| spec.id != id) {
        return;
    }
    with_store(|stored| {
        stored.tools.entry(id.to_string()).or_default().enabled = enabled;
    });
}

pub fn clear_tool_busy() {
    with_store(|stored| {
        for tool in stored.tools.values_mut() {
            tool.busy = false;
        }
    });
}

pub fn tools_pending_fetch() -> Vec<String> {
    read_tool_catalog()
        .rows
        .into_iter()
        .filter(|row| needs_fetch(row.fetchable, row.enabled, row.availability))
        .map(|row| row.id.to_string())
        .collect()
}

/// Fetch the given tools. At most two run at once. Scoop, Node, and Python each
/// keep a single lane so installs that share a package manager do not overlap.
pub fn acquire_tools(ids: &[String], finish_bootstrap: bool, on_update: impl Fn() + Sync) {
    let on_update = &on_update;
    if !ids.is_empty() {
        with_store(|stored| {
            for id in ids {
                if let Some(tool) = stored.tools.get_mut(id)
                    && tool.enabled
                    && tool.availability != "installed"
                {
                    tool.busy = true;
                }
            }
        });
        on_update();
        let jobs = ids
            .iter()
            .filter_map(|id| {
                let spec = specs().iter().find(|spec| spec.id == id)?;
                spec.fetchable().then(|| ((*id).clone(), spec.lane))
            })
            .collect();
        schedule_jobs(jobs, &|id| {
            acquire_one(id);
            on_update();
        });
    }
    if finish_bootstrap {
        with_store(|stored| {
            stored.bootstrapped = true;
            for tool in stored.tools.values_mut() {
                tool.busy = false;
            }
        });
        on_update();
    }
}

mod block;
mod fetch;
mod probe;
mod specs;
mod store;

#[cfg(test)]
pub(in crate::tools) use block::{catalog_alias, command_program_names, tool_unavailable_reason};
pub(in crate::tools) use fetch::*;
pub(in crate::tools) use probe::*;
pub(in crate::tools) use specs::*;
pub(in crate::tools) use store::*;

pub use block::{
    managed_tool_block_reason, managed_tool_location, managed_tools_brief,
    shell_command_block_reason,
};

#[cfg(test)]
mod tests;
