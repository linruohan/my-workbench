use crate::app::WorkbenchApp;
use crate::state::{AppNav, AppState};
use crate::style;
use crate::views::TasksPane;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnimationExt as _, *};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// 知识库文件列表与 `(len, mtime)`：正文搜索复用它，不再每次按键重扫目录。
pub(super) struct KbSearchIndex {
    root: String,
    entries: Vec<(String, String)>,
    stamps: HashMap<String, wb_host::KbFileStamp>,
    /// 列目录撞到上限（2000 篇）：文件索引与正文搜索只覆盖这部分。
    truncated: bool,
}

/// 正文匹配一次最多返回这么多条（再多也看不完，但要让用户知道被截了）。
pub(super) const BODY_HIT_LIMIT: usize = 12;
/// 冷路径（没有列目录索引时）扫盘最多读这么多文件。
pub(super) const BODY_SCAN_FILE_LIMIT: usize = 400;
/// 快速打开的知识库文件索引上限。
pub(super) const KB_INDEX_LIMIT: usize = 2_000;

#[derive(Clone)]
pub(super) struct PaletteItem {
    id: String,
    label: String,
    kind: &'static str,
    nav: Option<AppNav>,
    task_id: Option<String>,
    /// Hadron 会话：`(工作区下标, 会话 id)`。
    session: Option<(usize, String)>,
    kb_path: Option<String>,
}

pub struct CommandPalette {
    state: AppState,
    host: WeakEntity<WorkbenchApp>,
    tasks: WeakEntity<TasksPane>,
    query: Entity<InputState>,
    catalog: Vec<PaletteItem>,
    catalog_gen: u64,
    body_hits: Vec<PaletteItem>,
    body_for: String,
    /// Hadron 会话命中，跟目录一起刷新。
    session_hits: Vec<PaletteItem>,
    /// 每次输入递增：去抖后只有最后一版会真正扫库/扫会话。
    /// `Arc<AtomicU64>` 让后台扫描也能读到最新代次、提前退出。
    search_gen: Arc<AtomicU64>,
    /// 最近一次列目录的结果，作为正文搜索的索引（根变了就回落成扫盘）。
    kb_index: Option<Arc<KbSearchIndex>>,
    /// 最近一次正文搜索 / 正文扫描是否到上限：到上限时底部给一行「仅显示前 N 条」。
    body_truncated: bool,
    _subs: Vec<Subscription>,
}

impl CommandPalette {
    pub fn new(
        state: AppState,
        host: WeakEntity<WorkbenchApp>,
        tasks: WeakEntity<TasksPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("搜索任务、知识库、页面…"));
        let mut this = Self {
            state,
            host,
            tasks,
            query: query.clone(),
            catalog: Vec::new(),
            catalog_gen: 0,
            body_hits: Vec::new(),
            body_for: String::new(),
            session_hits: Vec::new(),
            search_gen: Arc::new(AtomicU64::new(0)),
            kb_index: None,
            body_truncated: false,
            _subs: Vec::new(),
        };
        // 宿主此刻仍在构造，会话列表先留空；打开面板时再由宿主传入。
        this.refresh_catalog(Vec::new(), cx);
        this._subs.push(
            cx.subscribe_in(&query, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.schedule_body_search(cx);
                }
                if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    cx.notify();
                }
                if let InputEvent::PressEnter { .. } = event {
                    if let Some(item) = this.filtered(cx).into_iter().next() {
                        this.activate(item, window, cx);
                    }
                }
            }),
        );
        this
    }

    fn filtered(&self, cx: &App) -> Vec<PaletteItem> {
        let raw = self.query.read(cx).value().to_string();
        let q = raw.trim().to_lowercase();
        let mut items: Vec<PaletteItem> = self
            .catalog
            .iter()
            .filter(|i| q.is_empty() || i.label.to_lowercase().contains(&q) || i.kind.contains(&q))
            .take(24)
            .cloned()
            .collect();
        // 目录截到 24 条时，会话不能被任务挤掉：单独把命中的会话补进来。
        let existing: std::collections::HashSet<String> =
            items.iter().map(|item| item.id.clone()).collect();
        for hit in &self.session_hits {
            if existing.contains(&hit.id) {
                continue;
            }
            if q.is_empty() || hit.label.to_lowercase().contains(&q) || hit.kind.contains(&q) {
                items.push(hit.clone());
            }
        }
        if q.chars().count() >= 2 && self.body_for.eq_ignore_ascii_case(raw.trim()) {
            let existing: std::collections::HashSet<String> =
                items.iter().filter_map(|i| i.kb_path.clone()).collect();
            for hit in &self.body_hits {
                let Some(path) = hit.kb_path.clone() else {
                    continue;
                };
                if existing.contains(&path) {
                    if hit.kind == "正文"
                        && let Some(item) = items
                            .iter_mut()
                            .find(|i| i.kb_path.as_deref() == Some(path.as_str()))
                    {
                        item.kind = "正文";
                        item.label = hit.label.clone();
                    }
                    continue;
                }
                items.push(hit.clone());
            }
        }
        items.truncate(30);
        items
    }

    fn activate(&mut self, item: PaletteItem, window: &mut Window, cx: &mut Context<Self>) {
        let opened_task = item.task_id.clone();
        let opened_session = item.session.clone();
        let query = self.query.read(cx).value().to_string();
        self.state.with_mut(|s| {
            if let Some(nav) = item.nav {
                if nav == AppNav::Settings && s.nav != AppNav::Settings {
                    s.nav_before_settings = s.nav;
                }
                s.nav = nav;
            }
            if let Some(id) = item.task_id.clone() {
                if let Some(task) = s.repo.get_task(&id) {
                    if task.project_id != wb_domain::INBOX_PROJECT_ID {
                        s.active_project_id = Some(task.project_id.clone());
                        s.nav = AppNav::Projects;
                    }
                }
                s.selected_task_id = Some(id);
            } else if item.id.starts_with("project-") {
                let pid = item.id.trim_start_matches("project-").to_string();
                s.active_project_id = Some(pid);
                s.active_tag_id = None;
                s.nav = AppNav::Projects;
            } else if item.id.starts_with("tag-") || item.id == "nav-tags" {
                s.active_tag_id = None;
                s.active_project_id = None;
                s.nav = AppNav::Tags;
            }
            if let Some(path) = item.kb_path {
                s.kb_current_file = Some(path);
                s.nav = AppNav::Knowledge;
                let q = query.trim();
                s.kb_pending_query = if q.is_empty() {
                    None
                } else {
                    Some(q.to_string())
                };
            }
            s.palette_open = false;
        });
        crate::state::persist_in_background(self.state.clone(), cx);
        self.state.remember_session();
        if let Some(id) = opened_task {
            self.tasks
                .update(cx, |tasks, cx| tasks.open_task_dialog(Some(id), window, cx))
                .ok();
        }
        if let Some((workspace, session_id)) = opened_session {
            self.host
                .update(cx, |app, cx| {
                    app.open_palette_session(workspace, &session_id, window, cx);
                })
                .ok();
        } else {
            self.host.update(cx, |_, cx| cx.notify()).ok();
        }
        cx.notify();
    }

    pub fn focus_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.focus_handle(cx).focus(window, cx);
    }
}

mod catalog;
mod render;
mod search;
