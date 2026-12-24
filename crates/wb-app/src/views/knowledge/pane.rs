//! 知识库面板：打开、编辑、查找与预览同步。

use super::*;

impl KnowledgePane {
    pub fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .line_number(true)
                .tab_size(TabSize {
                    tab_size: 2,
                    ..Default::default()
                })
                .searchable(false)
                .placeholder("选择文件开始编辑…")
        });
        let preview = cx.new(|cx| TextViewState::markdown("", cx));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("筛选文件名或正文"));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("查找"));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder("替换为"));
        let mut this = Self {
            state,
            files: Vec::new(),
            wikilink_index: WikilinkIndex::default(),
            file_meta: Arc::new(HashMap::new()),
            files_truncated: false,
            listing_rev: 0,
            tree_sig: String::new(),
            tree_pending_sig: String::new(),
            tree_build_gen: 0,
            tree_nodes: Vec::new(),
            expanded: HashSet::new(),
            tree_rows: Rc::new(Vec::new()),
            tree_flat_sig: String::new(),
            tree_list: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(240.)),
            tree_list_len: 0,
            revealed_current: None,
            loaded_root: None,
            editor: editor.clone(),
            preview,
            find,
            replace,
            current: None,
            filter,
            filter_query: String::new(),
            filter_hits: Vec::new(),
            search_gen: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            backlink_for: None,
            backlink_hits: Vec::new(),
            mode: KbMode::Live,
            replace_status: String::new(),
            preview_zoom: 1.0,
            table_wrap: false,
            find_open: false,
            find_word: false,
            find_case: false,
            find_regex: false,
            doc_lines: 1,
            doc_chars: 0,
            outgoing_cache: Vec::new(),
            outgoing_dirty: false,
            last_editor_scroll_y: 0.0,
            last_preview_px: 0.0,
            dirty: false,
            saved_text: String::new(),
            preview_dirty: false,
            preview_pending: false,
            preview_gen: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            preview_markdown: String::new(),
            align_to_cursor: false,
            save_pending: false,
            save_gen: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            save_lock: std::sync::Arc::new(Mutex::new(())),
            opening_path: None,
            open_gen: 0,
            pending_open: None,
            last_rescan: None,
            save_status: String::new(),
            outline: ScrollOutline::default(),
            outline_dirty: true,
            scrolls: HashMap::new(),
            _subs: Vec::new(),
        };
        this.spawn_live_scroll_sync(cx);
        cx.bind_keys([
            KeyBinding::new("ctrl-f", FindNote, None),
            KeyBinding::new("ctrl-s", SaveNote, None),
            KeyBinding::new("ctrl-1", SetModeLive, None),
            KeyBinding::new("ctrl-2", SetModeSource, None),
            KeyBinding::new("ctrl-3", SetModePreview, None),
            KeyBinding::new("ctrl-e", CycleMode, None),
            KeyBinding::new("ctrl-shift-e", LocateSource, None),
            KeyBinding::new("escape", CloseFind, None),
        ]);
        // 上次用的显示方式（对齐 winc：每类文件记住自己的三态）。
        this.mode = this
            .state
            .with(|s| KbMode::from_pref(&s.prefs.general.kb_mode));
        this.reload_files(cx);
        let last_note = this.state.with(|s| {
            if s.prefs.general.remember_last_note {
                s.prefs.general.last_note_path.clone()
            } else {
                None
            }
        });
        if let Some(path) = last_note {
            this.open_file(&path, window, cx);
        }
        this._subs
            .push(cx.subscribe(&editor, |this, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.refresh_doc_cache(&text);
                    this.mark_edited(cx);
                }
                cx.notify();
            }));
        this._subs.push(
            cx.subscribe(&this.filter, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.schedule_filter_search(cx);
                }
            }),
        );
        this._subs.push(cx.subscribe_in(
            &this.find,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter { shift, .. } => {
                    if *shift {
                        this.find_prev(window, cx);
                    } else {
                        this.find_next(window, cx);
                    }
                }
                InputEvent::Change => this.sync_editor_search(cx),
                _ => {}
            },
        ));
        this._subs.push(
            cx.subscribe_in(&editor, window, |this, input, event, _window, cx| {
                if matches!(event, InputEvent::Blur) {
                    let text = input.read(cx).value().to_string();
                    this.commit_text_in_background(text, cx);
                }
            }),
        );
        this
    }

    pub(super) fn schedule_filter_search(&mut self, cx: &mut Context<Self>) {
        let raw = self.filter.read(cx).value().to_string();
        let query = raw.trim().to_string();
        if query.chars().count() < 2 {
            self.filter_query = query;
            self.filter_hits.clear();
            self.listing_rev = self.listing_rev.wrapping_add(1);
            cx.notify();
            return;
        }
        let Some(root) = self.root() else {
            self.filter_hits.clear();
            self.listing_rev = self.listing_rev.wrapping_add(1);
            cx.notify();
            return;
        };
        let query_for_search = query.clone();
        // 面板已经为 wikilink 维护了一份文件列表，搜索直接复用；只有列表还没
        // 加载好时才回退到走盘扫描。
        let cached_files = self.files.clone();
        let cached_meta = Arc::clone(&self.file_meta);
        // 每次输入递增代次：被取代的扫描在下一个文件前退出，不再把整库扫完。
        let generation = self
            .search_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let gen_watch = self.search_gen.clone();
        cx.spawn(async move |this, cx| {
            // 打字时不要一字一扫：停手 150ms 才真的开始扫，中间被取代的代次
            // 直接退出，连一次走盘都不做。
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            if gen_watch.load(std::sync::atomic::Ordering::SeqCst) != generation {
                return;
            }
            let found = cx
                .background_executor()
                .spawn(async move {
                    if cached_files.is_empty() {
                        search_kb_content_cancellable(&root, &query_for_search, 800, 80, || {
                            gen_watch.load(std::sync::atomic::Ordering::SeqCst) != generation
                        })
                        .unwrap_or_default()
                    } else {
                        search_kb_indexed_cancellable(
                            &cached_files,
                            &cached_meta,
                            &query_for_search,
                            80,
                            || gen_watch.load(std::sync::atomic::Ordering::SeqCst) != generation,
                        )
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                let current = this.filter.read(cx).value().trim().to_string();
                if current != query {
                    return;
                }
                this.filter_query = query;
                this.filter_hits = found
                    .into_iter()
                    .map(|hit| {
                        let snippet = if hit.line > 0 {
                            Some(format!("L{} · {}", hit.line, hit.snippet))
                        } else {
                            None
                        };
                        (hit.path, hit.relative, snippet)
                    })
                    .collect();
                this.listing_rev = this.listing_rev.wrapping_add(1);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn library_label(&self) -> String {
        self.root()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "添加库".into())
    }

    pub(super) fn refresh_doc_cache(&mut self, text: &str) {
        let (lines, chars) = doc_stats(text);
        self.doc_lines = lines;
        self.doc_chars = chars;
        self.outgoing_cache = self.outgoing_links(text);
        self.outgoing_dirty = false;
    }

    /// Outgoing wikilinks from `body`: (display label, resolved abs path if any).
    pub(super) fn outgoing_links(&self, body: &str) -> Vec<(String, Option<String>)> {
        extract_wikilinks(body)
            .into_iter()
            .map(|target| {
                let resolved = self.wikilink_index.resolve(&target).map(str::to_string);
                (target, resolved)
            })
            .collect()
    }

    /// Kick a background scan for notes that `[[link]]` to `current_abs`.
    pub(super) fn ensure_backlinks(&mut self, current_abs: &str, cx: &mut Context<Self>) {
        if self.backlink_for.as_deref() == Some(current_abs) {
            return;
        }
        self.backlink_for = Some(current_abs.to_string());
        self.backlink_hits.clear();
        let current = current_abs.to_string();
        let files = self.files.clone();
        let index = self.wikilink_index.clone();
        let current_for_scan = current.clone();
        cx.spawn(async move |this, cx| {
            let hits = cx
                .background_executor()
                .spawn(async move { scan_backlinks(&current_for_scan, &files, &index) })
                .await;
            this.update(cx, |this, cx| {
                if this.backlink_for.as_deref() != Some(current.as_str()) {
                    return;
                }
                this.backlink_hits = hits;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
