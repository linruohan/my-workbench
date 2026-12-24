//! 知识库文件打开、库根与新建。

use super::*;

impl KnowledgePane {
    pub(super) fn root(&self) -> Option<PathBuf> {
        self.state.with(|s| {
            s.prefs
                .knowledge_current
                .clone()
                .or_else(|| s.prefs.knowledge_roots.first().cloned())
                .map(PathBuf::from)
        })
    }

    /// 面板被激活 / 定时 tick 时调用：外部编辑器、网盘同步、别的工具改了文件
    /// 以后，文件树、`[[链接]]` 解析、反向链接和正文搜索用的都是打开面板那一刻
    /// 的目录快照，所以这里后台重扫一次（节流，避免每次切页都扫）。
    pub fn rescan_if_stale(&mut self, cx: &mut Context<Self>) {
        if self.root().is_none() {
            return;
        }
        let now = Instant::now();
        if self
            .last_rescan
            .is_some_and(|at| now.duration_since(at) < RESCAN_THROTTLE)
        {
            return;
        }
        self.last_rescan = Some(now);
        self.reload_files(cx);
    }

    pub(super) fn reload_files(&mut self, cx: &mut Context<Self>) {
        let root_key = self.root().map(|p| p.to_string_lossy().to_string());
        let root_changed = self.loaded_root.as_deref() != root_key.as_deref();
        if root_changed {
            self.expanded.clear();
            self.loaded_root = root_key.clone();
        }
        self.backlink_for = None;
        self.backlink_hits.clear();
        let Some(root_key) = root_key else {
            self.files.clear();
            self.wikilink_index = WikilinkIndex::default();
            self.file_meta = Arc::new(HashMap::new());
            self.files_truncated = false;
            self.listing_rev = self.listing_rev.wrapping_add(1);
            self.tree_nodes.clear();
            self.tree_sig = format!("{}\n", self.listing_rev);
            self.tree_pending_sig.clear();
            self.tree_build_gen = self.tree_build_gen.wrapping_add(1);
            self.outgoing_dirty = true;
            return;
        };
        let root = PathBuf::from(&root_key);
        cx.spawn(async move |this, cx| {
            let listed = cx
                .background_executor()
                .spawn(async move {
                    let (entries, truncated) =
                        list_files_recursive_capped(&root, KB_FILE_LIMIT).unwrap_or_default();
                    let files: Vec<(String, String)> = entries
                        .iter()
                        .map(|e| (e.path.clone(), e.relative.clone()))
                        .collect();
                    let meta: HashMap<String, KbFileStamp> = entries
                        .into_iter()
                        .map(|e| (e.path, (e.len, e.mtime)))
                        .collect();
                    let wikilink_index = WikilinkIndex::build(&files);
                    let tree_entries: Vec<(String, String, Option<String>)> = files
                        .iter()
                        .map(|(path, relative)| (path.clone(), relative.clone(), None))
                        .collect();
                    let tree_nodes = build_kb_tree(&tree_entries);
                    (files, meta, truncated, wikilink_index, tree_nodes)
                })
                .await;
            this.update(cx, |this, cx| {
                let current = this.root().map(|p| p.to_string_lossy().to_string());
                if current.as_deref() != Some(root_key.as_str()) {
                    return;
                }
                let (files, meta, truncated, wikilink_index, tree_nodes) = listed;
                // 定时重扫常见情况是外部没改动：内容完全一致时不重建索引、
                // 不 bump listing_rev，免得无谓地重算文件树与搜索。
                if this.files == files && *this.file_meta == meta {
                    if this.files_truncated != truncated {
                        this.files_truncated = truncated;
                        cx.notify();
                    }
                    return;
                }
                this.files_truncated = truncated;
                this.files = files;
                this.wikilink_index = wikilink_index;
                this.file_meta = Arc::new(meta);
                this.listing_rev = this.listing_rev.wrapping_add(1);
                this.tree_nodes = tree_nodes;
                this.tree_sig = format!("{}\n", this.listing_rev);
                this.tree_pending_sig.clear();
                this.tree_build_gen = this.tree_build_gen.wrapping_add(1);
                this.outgoing_dirty = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn library_roots(&self) -> Vec<String> {
        self.state.with(|s| s.prefs.knowledge_roots.clone())
    }

    pub(super) fn switch_root(&mut self, path: String, cx: &mut Context<Self>) {
        let changed = self.state.with_mut(|s| {
            if s.prefs.knowledge_current.as_deref() == Some(path.as_str()) {
                return false;
            }
            s.prefs.knowledge_current = Some(path.clone());
            s.prefs.knowledge_recent.retain(|p| p != &path);
            s.prefs.knowledge_recent.insert(0, path);
            s.prefs.knowledge_recent.truncate(10);
            true
        });
        if !changed {
            return;
        }
        self.current = None;
        self.state.with_mut(|s| s.kb_current_file = None);
        self.state.persist_prefs();
        self.reload_files(cx);
        cx.notify();
    }

    pub(super) fn add_root(&mut self, cx: &mut Context<Self>) {
        crate::views::prompt_directory(cx, |this, dir, cx| {
            let Some(dir) = dir else {
                return;
            };
            let path = dir.to_string_lossy().to_string();
            this.state.with_mut(|s| {
                if !s.prefs.knowledge_roots.contains(&path) {
                    s.prefs.knowledge_roots.push(path.clone());
                }
                s.prefs.knowledge_current = Some(path.clone());
                s.prefs.knowledge_recent.retain(|p| p != &path);
                s.prefs.knowledge_recent.insert(0, path);
                s.prefs.knowledge_recent.truncate(10);
            });
            this.current = None;
            this.state.with_mut(|s| s.kb_current_file = None);
            this.state.persist_prefs();
            this.reload_files(cx);
            cx.notify();
        });
    }

    pub(super) fn open_file(&mut self, path: &str, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_at(path, None, cx);
    }

    pub(super) fn open_wiki_target(
        &mut self,
        note: &str,
        heading: Option<&str>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if note.is_empty() {
            if let Some(heading) = heading {
                self.reveal_preview_heading(heading, cx);
            }
            return;
        }
        let files = self.files.clone();
        let Some(path) = resolve_wikilink(note, &files).map(str::to_string) else {
            return;
        };
        let already_open = self.current.as_deref() == Some(path.as_str());
        if !already_open {
            self.open_file_at(&path, heading, cx);
        } else if let Some(heading) = heading {
            self.reveal_preview_heading(heading, cx);
        }
    }

    pub(super) fn open_file_at(
        &mut self,
        path: &str,
        heading: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        // 切文件前先把上一篇没落盘的修改写掉，否则直接丢失；顺手记住它的预览位置。
        if self.current.as_deref() != Some(path) {
            self.flush_pending(cx);
            if let Some(prev) = self.current.clone() {
                let px = self.preview_scroll_px(cx);
                self.scrolls.insert(prev, px);
            }
        }
        self.open_gen = self.open_gen.wrapping_add(1);
        let generation = self.open_gen;
        self.opening_path = Some(path.to_string());
        self.save_status = "正在打开…".into();
        cx.notify();
        let path = path.to_string();
        let heading = heading.map(str::to_string);
        cx.spawn(async move |this, cx| {
            let read_path = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    read_text(std::path::Path::new(&read_path)).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |this, cx| {
                if this.open_gen != generation {
                    return;
                }
                this.pending_open = Some(PendingOpen {
                    generation,
                    path,
                    heading,
                    result,
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 后台读盘完成后，在有 Window 的这一帧把正文填进编辑器。
    pub(super) fn apply_pending_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_open.take() else {
            return;
        };
        if pending.generation != self.open_gen {
            return;
        }
        self.opening_path = None;
        // 读盘期间用户仍可能改上一篇，填入新正文前先把未保存内容写掉。
        self.flush_pending(cx);
        match pending.result {
            Ok(text) => {
                let path = pending.path;
                self.current = Some(path.clone());
                let remember = self.state.with(|s| s.prefs.general.remember_last_note);
                self.state.with_mut(|s| {
                    s.kb_current_file = Some(path.clone());
                    if remember {
                        s.prefs.general.last_note_path = Some(path.clone());
                    }
                });
                if remember {
                    self.state.persist_prefs();
                }
                self.editor.update(cx, |input, cx| {
                    input.set_value(text.clone(), window, cx);
                });
                self.dirty = false;
                self.saved_text = text.clone();
                self.save_status = "已保存".into();
                self.refresh_doc_cache(&text);
                self.preview_dirty = true;
                self.preview_markdown.clear();
                self.rebuild_preview_async(cx);
                self.replace_status.clear();
                if let Some(heading) = pending.heading.as_deref() {
                    self.reveal_preview_heading(heading, cx);
                } else if let Some(px_down) = self.scrolls.get(&path).copied().filter(|p| *p > 1.0)
                {
                    // 回到这篇上次看到的位置；块高要等一帧量完，稍等再滚。
                    let target = path.clone();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(80))
                            .await;
                        this.update(cx, |this, cx| {
                            if this.current.as_deref() == Some(target.as_str()) {
                                this.scroll_preview_to_px(px_down, cx);
                            }
                        })
                        .ok();
                    })
                    .detach();
                }
                cx.notify();
            }
            Err(e) => {
                log::warn!("打开文件失败: {e}");
                if self.current.is_some() {
                    self.save_status = "已保存".into();
                } else {
                    self.save_status.clear();
                }
                cx.notify();
            }
        }
    }

    pub(super) fn reveal_preview_heading(&mut self, heading: &str, cx: &mut Context<Self>) {
        let heading = heading.to_string();
        cx.spawn(async move |this, cx| {
            for _ in 0..12 {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                let shown = this
                    .update(cx, |this, cx| {
                        if this.preview_dirty || this.preview_markdown.is_empty() {
                            return false;
                        }
                        let Some(range) = markdown_heading_range(&this.preview_markdown, &heading)
                        else {
                            return true;
                        };
                        this.preview
                            .update(cx, |state, cx| state.reveal_range(range, cx).is_ok())
                    })
                    .ok()
                    .unwrap_or(true);
                if shown {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn save_current(&mut self, text: &str, cx: &mut Context<Self>) {
        self.commit_text(text, cx);
    }

    pub(super) fn new_md(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root() else {
            return;
        };
        self.save_status = "正在新建…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { create_markdown(&root, "未命名").map_err(|e| e.to_string()) })
                .await;
            this.update(cx, |this, cx| match result {
                Ok(path) => {
                    this.reload_files(cx);
                    this.open_file_at(&path.to_string_lossy(), None, cx);
                }
                Err(e) => {
                    log::warn!("{e}");
                    this.save_status.clear();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
