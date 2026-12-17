use crate::state::AppState;
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState, TabSize};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::text::{
    FrontmatterPlugin, Link, MarkdownExtensions, TaskToggleEvent, TextView, TextViewState,
    TextViewStyle,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, *};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wb_domain::{
    FindFlags, WikilinkIndex, body_links_to_indexed, extract_wikilinks, find_spans,
    format_local_stamp, is_image_extension, now_ms, resolve_wikilink, split_wikilink_target,
};
use wb_host::{
    KbFileStamp, create_markdown, list_files_recursive_capped, read_text,
    search_kb_content_cancellable, search_kb_indexed_cancellable, write_text,
};

actions!(
    knowledge,
    [
        FindNote,
        CloseFind,
        SaveNote,
        SetModeLive,
        SetModeSource,
        SetModePreview,
        CycleMode,
        LocateSource
    ]
);

/// 编辑后多久刷新预览。太短会在连续输入时反复重排整篇文档。
const PREVIEW_DEBOUNCE: Duration = Duration::from_millis(150);
/// 编辑后多久自动落盘。
const AUTOSAVE_DELAY: Duration = Duration::from_millis(700);
/// 面板激活 / 定时 tick 时重扫外部文件变化的最小间隔。
const RESCAN_THROTTLE: Duration = Duration::from_secs(2);

/// 文件树 / `[[链接]]` 解析 / 反向链接的文件上限。
///
/// 以前是 2000 且完全静默：超过的个人库会「文件不见了、链接点了没反应」。
/// 提到 1 万篇覆盖绝大多数单人库；再大的库需要树做虚拟化 + 分页（见台账）。
const KB_FILE_LIMIT: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum KbMode {
    /// 分栏：左边源码可编辑，右边预览实时跟随。对齐 winc 的 `Split`。
    #[default]
    Live,
    /// 只显示源码。对齐 winc 的 `Source`。
    Source,
    /// 只显示预览（暂时只读）。对齐 winc 的 `Preview`。
    Preview,
}

impl KbMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Source => "source",
            Self::Preview => "preview",
        }
    }

    /// 认得历史值；未知或为空时回落到分栏，和旧版本行为一致。
    /// 历史上出现过 `fuse`（可编辑预览）与 `edit`，已取消，同样回落到分栏。
    fn from_pref(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "source" => Self::Source,
            "preview" => Self::Preview,
            _ => Self::Live,
        }
    }

    /// 下一态：Ctrl+E 在三者之间循环。
    fn next(self) -> Self {
        match self {
            Self::Live => Self::Source,
            Self::Source => Self::Preview,
            Self::Preview => Self::Live,
        }
    }
}

pub struct KnowledgePane {
    state: AppState,
    /// Absolute path and path relative to the library root.
    files: Vec<(String, String)>,
    /// `[[链接]]` 解析索引，与 `files` 同步重建。
    ///
    /// 编辑时每个按键都会重算正文里的出链，`resolve_wikilink` 是线性扫全部文件；
    /// 1 万篇 × 30 个链接就是 30 万次字符串分配。索引建一次后解析是 O(1)。
    wikilink_index: WikilinkIndex,
    /// `(len, mtime)` captured with `files`: the search reuses it as its cache key
    /// instead of one `stat` per file per keystroke.
    file_meta: Arc<HashMap<String, KbFileStamp>>,
    /// 列目录撞到 `KB_FILE_LIMIT`：库里还有文件没列出来，树下面给一行提示。
    files_truncated: bool,
    /// Bumps when the file list or content-search hits change.
    listing_rev: u64,
    tree_sig: String,
    tree_nodes: Vec<KbTreeNode>,
    /// Slash-separated directory keys that are expanded in the file tree.
    expanded: HashSet<String>,
    /// 文件树扁平化后的行（虚拟列表按行下标取），`tree_flat_sig` 变了才重建。
    tree_rows: Rc<Vec<KbTreeRow>>,
    tree_flat_sig: String,
    /// 文件树的虚拟列表：库大（上千篇）时不再每帧把全部行拼成元素。
    tree_list: gpui_kit::ListState,
    tree_list_len: usize,
    /// 上次滚动到可见的选中文件：打开文件（含命令面板跳转）时把树滚到它。
    revealed_current: Option<String>,
    loaded_root: Option<String>,
    editor: Entity<EditorState>,
    preview: Entity<TextViewState>,
    find: Entity<InputState>,
    replace: Entity<InputState>,
    current: Option<String>,
    filter: Entity<InputState>,
    /// Last background content search, keyed by the trimmed query.
    filter_query: String,
    filter_hits: Vec<(String, String, Option<String>)>,
    /// 搜索代次。新一次输入把它加一，旧扫描看到代次变了就提前收工。
    search_gen: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Current note whose backlinks were last computed.
    backlink_for: Option<String>,
    backlink_hits: Vec<(String, String)>,
    mode: KbMode,
    replace_status: String,
    preview_zoom: f32,
    table_wrap: bool,
    find_open: bool,
    find_word: bool,
    find_case: bool,
    find_regex: bool,
    doc_lines: usize,
    doc_chars: usize,
    outgoing_cache: Vec<(String, Option<String>)>,
    /// Wikilink targets depend on the file list, so reload marks them stale.
    outgoing_dirty: bool,
    last_editor_scroll_y: f32,
    last_preview_px: f32,
    /// 编辑器内容与磁盘不一致。自动保存与 Ctrl+S 都看它。
    dirty: bool,
    /// 最近一次读/写成功的磁盘内容，用来发现被外部应用改过。
    saved_text: String,
    /// 预览需要重渲染（编辑后置位，去抖后消费）。
    preview_dirty: bool,
    /// 已有一个预览去抖任务在等，避免每次按键都 spawn 一个。
    preview_pending: bool,
    /// 预览预处理的代次：输入快于转换时，旧任务的结果直接丢掉，只落最新一版
    /// （winc 后台解析同样只保留最新版本）。
    preview_gen: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// 切到预览后要把滚动对到光标所在位置，等预览排版完成再做。
    align_to_cursor: bool,
    /// 已有一个自动保存任务在等。
    save_pending: bool,
    /// 上次触发外部文件重扫的时间（节流用）。
    last_rescan: Option<Instant>,
    /// 底栏保存状态：`已保存` / `未保存` / 冲突提示。
    save_status: String,
    /// 滚动联动用的「源码行 ↔ 预览条目」映射。文档没变就复用，不必每帧重算。
    outline: ScrollOutline,
    outline_dirty: bool,
    /// 各笔记上次的预览滚动位置（像素）。切走再切回不回到顶部（winc 同样按文档记）。
    scrolls: HashMap<String, f32>,
    _subs: Vec<Subscription>,
}

struct KbTreeNode {
    name: String,
    /// Slash-separated path from the library root.
    key: String,
    file_path: Option<String>,
    snippet: Option<String>,
    children: Vec<KbTreeNode>,
}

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
            align_to_cursor: false,
            save_pending: false,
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
        if let Some(path) = last_note.filter(|path| std::path::Path::new(path).is_file()) {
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
                    this.commit_text(&text, cx);
                }
            }),
        );
        this
    }

    fn schedule_filter_search(&mut self, cx: &mut Context<Self>) {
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

    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        self.sync_editor_search(cx);
        let handle = self.find.read(cx).focus_handle(cx).clone();
        handle.focus(window, cx);
        cx.notify();
    }

    fn close_find(&mut self, cx: &mut Context<Self>) {
        if self.find_open {
            self.find_open = false;
        }
        self.editor.update(cx, |editor, cx| editor.close_search(cx));
        cx.notify();
    }

    /// Highlight plain-text matches in the editor. Word and regex searches stay
    /// on the custom matcher, which the built-in highlighter does not cover.
    fn sync_editor_search(&mut self, cx: &mut Context<Self>) {
        let query = self.find.read(cx).value().to_string();
        let plain = self.find_open && !query.is_empty() && !self.find_word && !self.find_regex;
        if !plain {
            self.editor.update(cx, |editor, cx| editor.close_search(cx));
            return;
        }
        let case_insensitive = !self.find_case;
        self.editor.update(cx, |editor, cx| {
            editor.set_search_query(query, case_insensitive, cx)
        });
    }

    fn find_flags(&self) -> FindFlags {
        FindFlags {
            whole_word: self.find_word,
            match_case: self.find_case,
            regex: self.find_regex,
        }
    }

    fn library_label(&self) -> String {
        self.root()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "添加库".into())
    }

    /// 立即按当前编辑器内容重建预览。切模式、打开文件时用，保证同一个版本。
    fn sync_preview(&mut self, cx: &mut Context<Self>) {
        let source = self.editor.read(cx).value();
        let rendered = self.preview_source(source.as_str());
        self.preview.update(cx, |state, cx| {
            state.set_text(&rendered, cx);
        });
        self.preview_dirty = false;
        self.outline_dirty = true;
    }

    /// 在后台重建预览，只保留最新一版。
    ///
    /// 参考 winc：解析与排版不在界面线程，输入快于解析时旧任务的结果直接丢掉。
    /// 以前这个转换（frontmatter、`[[链接]]`、图片路径）跑在 UI 线程，长笔记
    /// 连续输入会占满一帧的预算。
    fn rebuild_preview_async(&mut self, cx: &mut Context<Self>) {
        use std::sync::atomic::Ordering;
        let text = self.editor.read(cx).value().to_string();
        let files = self.files.clone();
        let generation = self.preview_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let watch = self.preview_gen.clone();
        cx.spawn(async move |this, cx| {
            let rendered = cx
                .background_executor()
                .spawn(async move { preview_markdown_in(&text, &files) })
                .await;
            // 已经有更新的版本在跑，这一版作废，不覆盖用户刚写的内容。
            if watch.load(Ordering::SeqCst) != generation {
                return;
            }
            this.update(cx, |this, cx| {
                this.preview
                    .update(cx, |state, cx| state.set_text(&rendered, cx));
                this.preview_dirty = false;
                this.outline_dirty = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 三态统一切换入口：先落盘，再复用同一份预览，最后记住选择。
    ///
    /// 对应 winc 的 `choose_preview_mode`：切换显示方式不重新解析，并把
    /// 选择记到下次启动。
    fn set_mode(&mut self, mode: KbMode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        if self.dirty {
            self.commit_text(&text, cx);
        }
        // 进分栏或预览前先刷新一次，避免看到上一版内容；切回源码则不必。
        if mode != KbMode::Source {
            self.sync_preview(cx);
        }
        self.mode = mode;
        self.state.with_mut(|s| {
            s.prefs.general.kb_mode = mode.as_str().to_string();
        });
        self.state.persist_prefs();
        if mode == KbMode::Preview {
            // 等预览排版完成再对准光标（winc 的 `align`）。
            self.align_to_cursor = true;
            self.request_align_preview(cx);
            // 块高要等第一帧量完才准，再补一次落到同一位置。
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                this.update(cx, |this, cx| {
                    if this.mode == KbMode::Preview {
                        this.align_preview_to_cursor(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// 切到预览后等列表排完，再把滚动对到光标行。
    fn request_align_preview(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for _ in 0..40 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let Ok(done) = this.update(cx, |this, cx| {
                    if !this.align_to_cursor {
                        return true;
                    }
                    if this.preview.read(cx).list_state().item_count() == 0 {
                        return false;
                    }
                    this.align_preview_to_cursor(cx);
                    this.align_to_cursor = false;
                    true
                }) else {
                    return;
                };
                if done {
                    return;
                }
            }
            // 一直没排完（例如超长文档）：放弃对齐，不再轮询。
            this.update(cx, |this, _| this.align_to_cursor = false).ok();
        })
        .detach();
    }

    /// 把预览滚到编辑器光标所在的块。
    fn align_preview_to_cursor(&mut self, cx: &mut Context<Self>) {
        let line = self.editor.read(cx).cursor_position().line as f32;
        let source = self.editor.read(cx).value().to_string();
        if self.outline_dirty {
            self.outline = markdown_scroll_outline(&source);
            self.outline_dirty = false;
        }
        let item = self.outline.item_for_line(line);
        self.scroll_preview_to_item(item, cx);
    }

    /// 预览里选中一段文字后，把源码光标移到它对应的地方（winc 的
    /// source one click away）。
    ///
    /// 预览源与原文只做了同行的改写（`[[链接]]`、行内高亮），行号一一对应，
    /// 所以按字节偏移换算行号是可靠的。
    fn locate_source_from_preview(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.preview.read(cx).selected_source_range() else {
            self.save_status = "先在预览里选中一段文字".into();
            cx.notify();
            return;
        };
        let text = self.editor.read(cx).value().to_string();
        if range.start > text.len() {
            self.save_status.clear();
            cx.notify();
            return;
        }
        let line = text[..range.start].bytes().filter(|b| *b == b'\n').count();
        // 只看预览时切回分栏，否则用户看不见光标落在哪里。
        if self.mode == KbMode::Preview {
            self.mode = KbMode::Live;
            self.state.with_mut(|s| {
                s.prefs.general.kb_mode = KbMode::Live.as_str().to_string();
            });
            self.state.persist_prefs();
        }
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(range.start..range.start, cx);
        });
        self.save_status = format!("已定位到第 {} 行", line + 1);
        cx.notify();
    }

    /// 编辑后标记脏数据：预览与磁盘都等静默一段再动手。
    ///
    /// 以前这两个动作都挂在 `render()` 里，滚动、光标闪烁、动画都会让整篇
    /// Markdown 重新转换 + 重新排版一次。
    fn mark_edited(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.preview_dirty = true;
        self.save_status = "未保存".into();
        if !self.preview_pending {
            self.preview_pending = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PREVIEW_DEBOUNCE).await;
                this.update(cx, |this, cx| {
                    this.preview_pending = false;
                    if this.preview_dirty {
                        this.rebuild_preview_async(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        if !self.save_pending {
            self.save_pending = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(AUTOSAVE_DELAY).await;
                this.update(cx, |this, cx| {
                    this.save_pending = false;
                    if this.dirty {
                        let text = this.editor.read(cx).value().to_string();
                        this.commit_text(&text, cx);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// 把编辑器内容写入当前笔记。磁盘内容被外部改过时不覆盖，而是把手上的
    /// 这版另存为 `*.conflict-<时间戳>.md` 并切过去继续编辑。
    ///
    /// 返回是否真的发生了写入。
    fn commit_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.current.clone() else {
            self.dirty = false;
            return false;
        };
        if text == self.saved_text {
            self.dirty = false;
            self.save_status = "已保存".into();
            return false;
        }
        if let Ok(on_disk) = read_text(std::path::Path::new(&path))
            && on_disk != self.saved_text
            && on_disk != text
        {
            let conflict = conflict_path(std::path::Path::new(&path));
            if let Err(e) = write_text(&conflict, text) {
                log::warn!("写冲突副本失败: {e}");
                self.save_status = format!("保存失败：{e}");
                return false;
            }
            let name = conflict
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "冲突副本".into());
            let target = conflict.to_string_lossy().to_string();
            self.current = Some(target.clone());
            self.saved_text = text.to_string();
            self.dirty = false;
            self.save_status = format!("文件被外部修改，本版已另存为 {name}");
            self.state.with_mut(|s| s.kb_current_file = Some(target));
            self.reload_files(cx);
            cx.notify();
            return true;
        }
        match write_text(std::path::Path::new(&path), text) {
            Ok(()) => {
                self.saved_text = text.to_string();
                self.dirty = false;
                self.save_status = "已保存".into();
                true
            }
            Err(e) => {
                log::warn!("保存失败: {e}");
                self.save_status = format!("保存失败：{e}");
                false
            }
        }
    }

    /// 关闭窗口 / 切页前把所有未落盘的编辑写掉。
    pub fn flush_pending(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        if self.dirty || text != self.saved_text {
            self.commit_text(&text, cx);
        }
    }

    fn spawn_live_scroll_sync(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // 实时联动只在知识库页面的「实时」模式里有用。看不到时放慢到
            // 400ms，避免常驻 32ms 轮询白白唤醒 UI 线程。
            let mut wait_ms = 32u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(wait_ms))
                    .await;
                match this.update(cx, |pane, cx| pane.live_scroll_step(cx)) {
                    Ok(wanted) => wait_ms = if wanted { 32 } else { 400 },
                    Err(_) => break,
                }
            }
        })
        .detach();
    }

    /// 当前是否真需要做编辑区 ↔ 预览的实时联动。
    fn live_scroll_wanted(&self) -> bool {
        if self.mode != KbMode::Live || self.current.is_none() {
            return false;
        }
        self.state.with(|s| {
            s.nav == crate::state::AppNav::Knowledge
                || (s.nav == crate::state::AppNav::Settings
                    && s.nav_before_settings == crate::state::AppNav::Knowledge)
        })
    }

    /// 返回是否仍需密集轮询。
    fn live_scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.live_scroll_wanted() {
            return false;
        }
        self.tick_live_scroll(cx);
        true
    }

    fn tick_live_scroll(&mut self, cx: &mut Context<Self>) {
        if self.mode != KbMode::Live || self.current.is_none() {
            return;
        }
        let Some(line_height) = self.editor.read(cx).line_height() else {
            return;
        };
        let line_h = f32::from(line_height);
        if line_h <= 0.0 {
            return;
        }

        let (editor_y, editor_min) = {
            let editor = self.editor.read(cx);
            let content_h = editor.content_height_f64();
            let view_h = f64::from(f32::from(editor.input_bounds().size.height));
            let min_y = (view_h - content_h).min(0.0);
            let y = editor.scroll_y_f64().clamp(min_y, 0.0);
            (y as f32, min_y as f32)
        };
        let (preview_px, preview_max) = {
            let list = self.preview.read(cx).list_state();
            let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
            let y = (-f32::from(list.scroll_px_offset_for_scrollbar().y)).clamp(0.0, max);
            (y, max)
        };

        let de = (editor_y - self.last_editor_scroll_y).abs();
        let dp = (preview_px - self.last_preview_px).abs();
        if de < 1.0 && dp < 1.0 {
            return;
        }
        // 大纲只在文档变化后重建一次；滚动时直接查缓存。
        //
        // 这里不能无条件 `value().to_string()`：这个 tick 32ms 一拍，5000 字的笔记
        // 等于每秒克隆 31 次整篇正文（含一次大 String 分配与释放），纯滚动时全浪费。
        if self.outline_dirty {
            let source = self.editor.read(cx).value().to_string();
            if source.is_empty() {
                return;
            }
            self.outline = markdown_scroll_outline(&source);
            self.outline_dirty = false;
        }

        const END_PX: f32 = 4.0;
        let editor_at_end = editor_min < -1.0 && editor_y <= editor_min + END_PX;
        let preview_at_end = preview_max > 1.0 && preview_px >= preview_max - END_PX;

        if de >= dp {
            if editor_at_end {
                self.scroll_preview_to_px(preview_max, cx);
            } else {
                let editor_line = (-editor_y / line_h).max(0.0);
                let item = self.outline.item_for_line(editor_line);
                self.scroll_preview_to_item(item, cx);
            }
            self.last_editor_scroll_y = editor_y;
            self.last_preview_px = self.preview_scroll_px(cx);
        } else if preview_at_end {
            self.editor.update(cx, |editor, cx| {
                editor.set_scroll_y_f64(editor_min as f64, cx);
            });
            self.last_preview_px = preview_px;
            self.last_editor_scroll_y = editor_min;
        } else {
            let preview_top = self.preview.read(cx).list_state().logical_scroll_top();
            let preview_item = preview_top.item_ix as f32
                + f32::from(preview_top.offset_in_item) / line_h.max(1.0);
            let line = self.outline.line_for_item(preview_item);
            let y = (-(line * line_h)).clamp(editor_min, 0.0);
            self.editor.update(cx, |editor, cx| {
                editor.set_scroll_y_f64(y as f64, cx);
            });
            self.last_preview_px = preview_px;
            self.last_editor_scroll_y = y;
        }
    }

    fn preview_scroll_px(&self, cx: &App) -> f32 {
        let list = self.preview.read(cx).list_state();
        let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
        (-f32::from(list.scroll_px_offset_for_scrollbar().y)).clamp(0.0, max)
    }

    fn scroll_preview_to_px(&self, px_down: f32, cx: &mut Context<Self>) {
        self.preview.update(cx, |state, cx| {
            let list = state.list_state();
            let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
            let y = px_down.clamp(0.0, max);
            list.set_offset_from_scrollbar(point(px(0.), px(-y)));
            cx.notify();
        });
    }

    fn scroll_preview_to_item(&self, item: f32, cx: &mut Context<Self>) {
        self.preview.update(cx, |state, cx| {
            let list = state.list_state();
            if list.item_count() == 0 {
                return;
            }
            let max_ix = list.item_count() - 1;
            let ix = (item.floor() as usize).min(max_ix);
            let frac = (item - ix as f32).clamp(0.0, 1.0);
            let item_h = list
                .bounds_for_item(ix)
                .map(|b| b.size.height)
                .unwrap_or(px(0.));
            let offset = item_h * frac;
            list.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: offset,
            });
            let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
            let y = (-f32::from(list.scroll_px_offset_for_scrollbar().y)).clamp(0.0, max);
            list.set_offset_from_scrollbar(point(px(0.), px(-y)));
            cx.notify();
        });
    }

    fn preview_style(&self, cx: &App) -> TextViewStyle {
        let mut style = kb_preview_style(cx.theme(), self.preview_zoom);
        if !self.table_wrap {
            let mut table = style.table.clone();
            table.overflow.x = Some(Overflow::Scroll);
            style = style.table(table);
        }
        style
    }

    fn cycle_preview_zoom(&mut self, cx: &mut Context<Self>) {
        self.preview_zoom = if self.preview_zoom >= 1.35 {
            0.9
        } else {
            (self.preview_zoom + 0.1).min(1.35)
        };
        self.preview
            .update(cx, |state, cx| state.invalidate_inline_layout(cx));
        cx.notify();
    }

    fn kb_preview(&self, entity: &WeakEntity<KnowledgePane>, cx: &App) -> TextView {
        let entity = entity.clone();
        let note_dir = self
            .current
            .as_ref()
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let lib_root = self.root();
        let files = self.files.clone();
        TextView::new(&self.preview)
            .scrollable(true)
            .selectable(true)
            .style(self.preview_style(cx))
            .text_size(rems(self.preview_zoom))
            .markdown_extensions(kb_markdown_extensions())
            .image_source(move |uri| {
                kb_preview_image_source(
                    uri.as_ref(),
                    note_dir.as_deref(),
                    lib_root.as_deref(),
                    &files,
                )
            })
            .px_5()
            .py_4()
            .code_block_actions(|code_block, _window, _cx| {
                h_flex()
                    .gap_1()
                    .child(Clipboard::new("kb-copy-block").value(code_block.code()))
            })
            .on_task_toggle({
                let entity = entity.clone();
                move |event, window, cx| kb_toggle_task(&entity, event, window, cx)
            })
            .link({
                let entity = entity.clone();
                move |link: &Link, cx| {
                    let mut out = link.clone();
                    if let Some((note, _)) = parse_wiki_href(link.url.as_str()) {
                        if !note.is_empty() {
                            let found = entity.upgrade().is_some_and(|view| {
                                resolve_wikilink(&note, &view.read(cx).files).is_some()
                            });
                            if !found {
                                out = out.unresolved(true);
                            }
                        }
                    }
                    Some(out)
                }
            })
            .link_tooltip({
                let entity = entity.clone();
                move |url, window, cx| {
                    Tooltip::new(wiki_link_tooltip(url.as_str(), &entity, cx)).build(window, cx)
                }
            })
            .on_link_click(move |url, event, window, cx| {
                if event.is_right_click() {
                    return;
                }
                let url = url.as_str();
                if let Some((note, heading)) = parse_wiki_href(url) {
                    if let Some(view) = entity.upgrade() {
                        view.update(cx, |this, cx| {
                            this.open_wiki_target(&note, heading.as_deref(), window, cx);
                        });
                    }
                    return;
                }
                cx.open_url(url);
            })
    }

    fn kb_source_editor(&self, cx: &Context<Self>) -> impl IntoElement {
        // 源码模式跟界面字体/字号走（Obsidian 同款）：底色已随主题，字体也和
        // 右边渲染预览对齐；等宽字体只留给预览里的代码块。
        // 上下 padding 与预览的 `py_4` 一致，分栏滚动时两边内容起点对齐。
        div().size_full().py_4().child(
            Editor::new(&self.editor)
                .h(relative(1.))
                .p_0()
                .border_0()
                .font_family(cx.theme().font_family.clone())
                .text_size(cx.theme().font_size),
        )
    }

    fn root(&self) -> Option<PathBuf> {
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

    fn reload_files(&mut self, cx: &mut Context<Self>) {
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
            self.outgoing_dirty = true;
            return;
        };
        let root = PathBuf::from(&root_key);
        cx.spawn(async move |this, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move {
                    list_files_recursive_capped(&root, KB_FILE_LIMIT).unwrap_or_default()
                })
                .await;
            this.update(cx, |this, cx| {
                let current = this.root().map(|p| p.to_string_lossy().to_string());
                if current.as_deref() != Some(root_key.as_str()) {
                    return;
                }
                let (entries, truncated) = entries;
                let files: Vec<(String, String)> = entries
                    .iter()
                    .map(|e| (e.path.clone(), e.relative.clone()))
                    .collect();
                let meta: HashMap<String, KbFileStamp> = entries
                    .into_iter()
                    .map(|e| (e.path, (e.len, e.mtime)))
                    .collect();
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
                this.wikilink_index = WikilinkIndex::build(&this.files);
                this.file_meta = Arc::new(meta);
                this.listing_rev = this.listing_rev.wrapping_add(1);
                this.outgoing_dirty = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn library_roots(&self) -> Vec<String> {
        self.state.with(|s| s.prefs.knowledge_roots.clone())
    }

    fn switch_root(&mut self, path: String, cx: &mut Context<Self>) {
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

    fn add_root(&mut self, cx: &mut Context<Self>) {
        super::prompt_directory(cx, |this, dir, cx| {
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

    fn preview_source(&self, body: &str) -> String {
        preview_markdown_in(body, &self.files)
    }

    fn open_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_at(path, None, window, cx);
    }

    fn open_wiki_target(
        &mut self,
        note: &str,
        heading: Option<&str>,
        window: &mut Window,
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
            self.open_file_at(&path, heading, window, cx);
        } else if let Some(heading) = heading {
            self.reveal_preview_heading(heading, cx);
        }
    }

    fn open_file_at(
        &mut self,
        path: &str,
        heading: Option<&str>,
        window: &mut Window,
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
        match read_text(std::path::Path::new(path)) {
            Ok(text) => {
                self.current = Some(path.to_string());
                let remember = self.state.with(|s| s.prefs.general.remember_last_note);
                self.state.with_mut(|s| {
                    s.kb_current_file = Some(path.to_string());
                    if remember {
                        s.prefs.general.last_note_path = Some(path.to_string());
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
                self.preview.update(cx, |state, cx| {
                    state.set_text(&self.preview_source(&text), cx);
                });
                self.replace_status.clear();
                if let Some(heading) = heading {
                    self.reveal_preview_heading(heading, cx);
                } else if let Some(px_down) = self.scrolls.get(path).copied().filter(|p| *p > 1.0) {
                    // 回到这篇上次看到的位置；块高要等一帧量完，稍等再滚。
                    let target = path.to_string();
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
            Err(e) => log::warn!("打开文件失败: {e}"),
        }
    }

    fn reveal_preview_heading(&mut self, heading: &str, cx: &mut Context<Self>) {
        let heading = heading.to_string();
        cx.spawn(async move |this, cx| {
            for _ in 0..12 {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                let shown = this
                    .update(cx, |this, cx| {
                        let text = this.preview_source(&this.editor.read(cx).value());
                        let Some(range) = markdown_heading_range(&text, &heading) else {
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

    fn save_current(&mut self, text: &str, cx: &mut Context<Self>) {
        self.commit_text(text, cx);
    }

    fn new_md(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root() else {
            return;
        };
        match create_markdown(&root, "未命名") {
            Ok(path) => {
                self.reload_files(cx);
                self.open_file(&path.to_string_lossy(), window, cx);
            }
            Err(e) => log::warn!("{e}"),
        }
    }

    fn find_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        let cursor = self.editor.read(cx).selected_range().end;
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => self.replace_status = err,
            Ok(spans) if spans.is_empty() => self.replace_status = "未找到".into(),
            Ok(spans) => {
                let ix = spans
                    .iter()
                    .position(|(start, _)| *start >= cursor)
                    .unwrap_or(0);
                let (start, end) = spans[ix];
                self.editor.update(cx, |input, cx| {
                    input.set_selected_range(start..end, cx);
                });
                self.replace_status = format!("第 {}/{} 处", ix + 1, spans.len());
            }
        }
        let _ = window;
        cx.notify();
    }

    fn find_prev(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        let cursor = self.editor.read(cx).selected_range().start;
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => self.replace_status = err,
            Ok(spans) if spans.is_empty() => self.replace_status = "未找到".into(),
            Ok(spans) => {
                let ix = spans
                    .iter()
                    .rposition(|(start, _)| *start < cursor)
                    .unwrap_or(spans.len() - 1);
                let (start, end) = spans[ix];
                self.editor.update(cx, |input, cx| {
                    input.set_selected_range(start..end, cx);
                });
                self.replace_status = format!("第 {}/{} 处", ix + 1, spans.len());
            }
        }
        let _ = window;
        cx.notify();
    }

    fn replace_once(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        let replacement = self.replace.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        let selected = self.editor.read(cx).selected_range();
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => {
                self.replace_status = err;
                cx.notify();
            }
            Ok(spans) => {
                let hit = spans
                    .iter()
                    .copied()
                    .find(|(start, end)| *start == selected.start && *end == selected.end)
                    .or_else(|| {
                        let cursor = selected.end;
                        spans
                            .iter()
                            .copied()
                            .find(|(start, _)| *start >= cursor)
                            .or_else(|| spans.first().copied())
                    });
                let Some((start, end)) = hit else {
                    self.replace_status = "未找到".into();
                    cx.notify();
                    return;
                };
                let mut next = String::with_capacity(text.len());
                next.push_str(&text[..start]);
                next.push_str(&replacement);
                next.push_str(&text[end..]);
                let caret = start + replacement.len();
                self.editor.update(cx, |input, cx| {
                    input.set_value(&next, window, cx);
                    input.set_selected_range(caret..caret, cx);
                });
                self.save_current(&next, cx);
                self.replace_status = "已替换 1 处".into();
                cx.notify();
            }
        }
    }

    fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = self.find.read(cx).value().to_string();
        let replacement = self.replace.read(cx).value().to_string();
        if needle.is_empty() {
            self.replace_status = "请输入查找内容".into();
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        match find_spans(&text, &needle, self.find_flags()) {
            Err(err) => {
                self.replace_status = err;
                cx.notify();
            }
            Ok(spans) if spans.is_empty() => {
                self.replace_status = "未找到".into();
                cx.notify();
            }
            Ok(spans) => {
                let count = spans.len();
                let mut next = String::with_capacity(text.len());
                let mut last = 0;
                for (start, end) in spans {
                    next.push_str(&text[last..start]);
                    next.push_str(&replacement);
                    last = end;
                }
                next.push_str(&text[last..]);
                self.editor.update(cx, |input, cx| {
                    input.set_value(&next, window, cx);
                });
                self.save_current(&next, cx);
                self.replace_status = format!("已全部替换 {count} 处");
                cx.notify();
            }
        }
    }

    fn refresh_doc_cache(&mut self, text: &str) {
        let (lines, chars) = doc_stats(text);
        self.doc_lines = lines;
        self.doc_chars = chars;
        self.outgoing_cache = self.outgoing_links(text);
        self.outgoing_dirty = false;
    }

    /// Outgoing wikilinks from `body`: (display label, resolved abs path if any).
    fn outgoing_links(&self, body: &str) -> Vec<(String, Option<String>)> {
        extract_wikilinks(body)
            .into_iter()
            .map(|target| {
                let resolved = self.wikilink_index.resolve(&target).map(str::to_string);
                (target, resolved)
            })
            .collect()
    }

    /// Kick a background scan for notes that `[[link]]` to `current_abs`.
    fn ensure_backlinks(&mut self, current_abs: &str, cx: &mut Context<Self>) {
        if self.backlink_for.as_deref() == Some(current_abs) {
            return;
        }
        self.backlink_for = Some(current_abs.to_string());
        self.backlink_hits.clear();
        let current = current_abs.to_string();
        let files = self.files.clone();
        let current_for_scan = current.clone();
        cx.spawn(async move |this, cx| {
            let hits = cx
                .background_executor()
                .spawn(async move { scan_backlinks(&current_for_scan, &files) })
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

fn scan_backlinks(current_abs: &str, files: &[(String, String)]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // 索引建一次：否则每篇笔记的 `body_links_to` 都要重新扫全文并生成键。
    let index = WikilinkIndex::build(files);
    for (abs, rel) in files {
        if abs == current_abs {
            continue;
        }
        let is_md = Path::new(abs)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| {
                let e = e.to_ascii_lowercase();
                e == "md" || e == "markdown"
            });
        if !is_md {
            continue;
        }
        if out.len() >= 40 {
            break;
        }
        let Ok(text) = read_text(Path::new(abs)) else {
            continue;
        };
        if body_links_to_indexed(&text, current_abs, &index) {
            out.push((abs.clone(), rel.clone()));
        }
    }
    out
}

fn kb_surface(
    cx: &Context<KnowledgePane>,
    title: &str,
    body: impl IntoElement,
) -> impl IntoElement {
    let border = style::hairline(cx);
    let radius = style::panel_radius(cx);
    let muted = cx.theme().muted_foreground;
    let secondary = style::card(cx);
    v_flex()
        .size_full()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .overflow_hidden()
        .child(
            h_flex()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .bg(secondary)
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(muted)
                        .child(title.to_string()),
                ),
        )
        .child(div().flex_1().overflow_hidden().child(body))
}

fn doc_stats(text: &str) -> (usize, usize) {
    let lines = text.lines().count().max(1);
    let chars = text.chars().count();
    (lines, chars)
}

/// Preview 取色：全部从当前 `Theme` 派生，不自带固定色板。
struct KbPreviewPalette {
    primary: Hsla,
    internal_link: Hsla,
    bold: Hsla,
    italic: Hsla,
    code_bg: Hsla,
    code_border: Hsla,
    hr: Hsla,
    selection: Hsla,
    table_head: Hsla,
    table_border: Hsla,
}

fn kb_preview_palette(theme: &Theme) -> KbPreviewPalette {
    KbPreviewPalette {
        primary: theme.primary,
        // 链接用 `link` 语义色（preset 点缀色，对比度足够）。不能用 `accent`：
        // 那是「悬停背景」表面色（bg_surface_raised），拿来做文字色几乎看不见。
        internal_link: theme.link,
        bold: theme.foreground,
        italic: theme.foreground,
        code_bg: theme.secondary,
        code_border: theme.border,
        hr: theme.border,
        selection: theme.selection,
        table_head: theme.secondary,
        table_border: theme.border,
    }
}

/// 六级标题的彩虹条颜色：从当前主题的基色取（preset 桥接把它们接到
/// 各 preset 的点缀色上），不再硬编码 Obsidian snippet 的固定 HSL。
fn kb_heading_accents(theme: &Theme) -> [Hsla; 6] {
    [
        theme.primary,
        theme.magenta,
        theme.yellow,
        theme.green,
        theme.cyan,
        theme.blue,
    ]
}

fn kb_heading_accent(level: u8, accents: &[Hsla; 6]) -> Hsla {
    accents[(level as usize).clamp(1, 6) - 1]
}

fn kb_heading_style(level: u8, base: Pixels, accents: &[Hsla; 6]) -> StyleRefinement {
    let accent = kb_heading_accent(level, accents);
    let size = kb_heading_size(level, base);
    let weight = match level {
        1 | 2 => FontWeight::EXTRA_BOLD,
        3 => FontWeight::BOLD,
        _ => FontWeight::SEMIBOLD,
    };
    let pad_y = match level {
        1 => px(8.),
        2 => px(6.),
        3 => px(4.),
        _ => px(2.),
    };
    StyleRefinement::default()
        .text_size(size)
        .font_weight(weight)
        .text_color(accent)
        .border_l(px(4.))
        .border_color(accent)
        .pl_3()
        .py(pad_y)
        .rounded_l(px(10.))
        .bg(accent.opacity(0.16))
}

fn kb_heading_size(level: u8, base: Pixels) -> Pixels {
    let scale = match level {
        1 => 2.0,
        2 => 1.6,
        3 => 1.3,
        4 => 1.12,
        5 => 1.0,
        _ => 0.88,
    };
    base * scale
}

fn kb_preview_style(theme: &Theme, zoom: f32) -> TextViewStyle {
    let palette = kb_preview_palette(theme);
    let accents = kb_heading_accents(theme);
    let mut code = StyleRefinement::default()
        .p_3()
        .rounded(px(8.))
        .border_1()
        .border_color(palette.code_border)
        .bg(palette.code_bg)
        .font_family(theme.mono_font_family.clone())
        .max_h(px(360.));
    code.overflow.y = Some(Overflow::Scroll);
    let heading_base = theme.font_size * zoom;
    let mut style = TextViewStyle::default()
        .paragraph_gap(rems(0.85))
        .heading_font_size(kb_heading_size)
        .heading(move |level| kb_heading_style(level, heading_base, &accents))
        .link(palette.internal_link)
        .unresolved_link(theme.danger)
        .list(
            StyleRefinement::default()
                .text_color(palette.internal_link)
                .font_weight(FontWeight::BOLD),
        )
        .blockquote(
            StyleRefinement::default()
                .border_l(px(3.))
                .border_color(palette.primary)
                .pl_3()
                .py_1()
                .rounded_r(px(6.))
                .bg(palette.primary.opacity(0.08))
                .text_color(palette.italic),
        )
        .code_block(code)
        .code_background(palette.code_bg)
        .inline_code(HighlightStyle {
            color: Some(palette.bold),
            background_color: Some(palette.code_bg),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        })
        .inline_code_box(
            StyleRefinement::default()
                .px_1()
                .py(px(1.))
                .rounded(px(4.))
                .border_1()
                .border_color(palette.code_border)
                .bg(palette.code_bg)
                .text_color(palette.bold)
                .font_family(theme.mono_font_family.clone()),
        )
        .table(
            StyleRefinement::default()
                .rounded(px(8.))
                .border_1()
                .border_color(palette.table_border),
        )
        .table_head(
            StyleRefinement::default()
                .bg(palette.table_head)
                .text_color(palette.internal_link)
                .font_weight(FontWeight::SEMIBOLD)
                .px_3()
                .py_2(),
        )
        .table_cell(StyleRefinement::default().px_3().py_2())
        .table_row_hover(palette.internal_link.opacity(0.12))
        .border(palette.hr)
        .selection(palette.selection);
    style.heading_base_font_size = theme.font_size * zoom;
    style.highlight_theme = theme.highlight_theme.clone();
    style.is_dark = theme.is_dark();
    style
}

/// callout 颜色在渲染时从当前主题解析（`pick` 是静态取色函数，
/// 这样缓存在 `OnceLock` 里的扩展插件也能跟随主题切换）。
fn kb_callout(
    label: &'static str,
    icon: IconName,
    pick: fn(&Theme) -> Hsla,
) -> impl Fn(&mut Window, &mut App) -> Div + Send + Sync + 'static {
    move |_, cx| {
        let color = pick(cx.theme());
        v_flex()
            .p_3()
            .gap_2()
            .rounded(px(8.))
            .border_1()
            .border_color(color.opacity(0.45))
            .bg(color.opacity(0.1))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_color(color)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Icon::new(icon.clone()).text_color(color))
                    .child(label),
            )
    }
}

fn kb_markdown_extensions() -> MarkdownExtensions {
    static EXTENSIONS: std::sync::OnceLock<MarkdownExtensions> = std::sync::OnceLock::new();
    EXTENSIONS
        .get_or_init(|| {
            // callout 用语义色，渲染时才从当前主题解析，随 preset 走。
            MarkdownExtensions::default()
                .frontmatter()
                .plugin(FrontmatterPlugin::new())
                .block_surface("note", kb_callout("笔记", IconName::Info, |t| t.info))
                .block_surface("info", kb_callout("信息", IconName::Info, |t| t.info))
                .block_surface("abstract", kb_callout("摘要", IconName::Info, |t| t.info))
                .block_surface("summary", kb_callout("摘要", IconName::Info, |t| t.info))
                .block_surface("tldr", kb_callout("要点", IconName::Info, |t| t.info))
                .block_surface("faq", kb_callout("FAQ", IconName::Info, |t| t.info))
                .block_surface(
                    "tip",
                    kb_callout("提示", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "hint",
                    kb_callout("提示", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "todo",
                    kb_callout("待办", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "success",
                    kb_callout("成功", IconName::CircleCheck, |t| t.success),
                )
                .block_surface(
                    "warning",
                    kb_callout("警告", IconName::TriangleAlert, |t| t.warning),
                )
                .block_surface(
                    "important",
                    kb_callout("重要", IconName::Star, |t| t.primary),
                )
                .block_surface("example", kb_callout("示例", IconName::Star, |t| t.primary))
                .block_surface(
                    "caution",
                    kb_callout("注意", IconName::CircleX, |t| t.danger),
                )
                .block_surface(
                    "danger",
                    kb_callout("危险", IconName::CircleX, |t| t.danger),
                )
                .block_surface("bug", kb_callout("缺陷", IconName::CircleX, |t| t.danger))
                .block_surface("error", kb_callout("错误", IconName::CircleX, |t| t.danger))
                .block_surface(
                    "failure",
                    kb_callout("失败", IconName::CircleX, |t| t.danger),
                )
                .block_surface(
                    "quote",
                    kb_callout("引用", IconName::Info, |t| t.foreground),
                )
        })
        .clone()
}

/// Turn `[[note]]` / `[[note|别名]]` into Markdown links for the preview pane.
fn wikilinks_for_preview_in(body: &str, files: &[(String, String)]) -> String {
    let mut out = String::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 3 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            if let Some(rel) = body[i + 2..].find("]]") {
                let inner = &body[i + 2..i + 2 + rel];
                let target = inner.split('|').next().unwrap_or(inner).trim();
                let label = inner.split('|').nth(1).unwrap_or(target).trim();
                if !target.is_empty() {
                    let bang = i > 0 && bytes[i - 1] == b'!';
                    let is_image = Path::new(target)
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(is_image_extension);
                    if is_image && bang {
                        out.pop();
                        out.push_str("![");
                        out.push_str(label);
                        out.push_str("](");
                        out.push_str(&markdown_image_dest(target));
                        out.push(')');
                    } else {
                        if bang {
                            out.pop();
                            out.push_str(&wiki_embed_for_preview(target, label, files));
                        } else {
                            out.push('[');
                            out.push_str(label);
                            out.push_str("](");
                            out.push_str(&wiki_href(target));
                            out.push(')');
                        }
                    }
                    i = i + 2 + rel + 2;
                    continue;
                }
            }
        }
        let ch = body[i..].chars().next().unwrap();
        let len = ch.len_utf8();
        out.push(ch);
        i += len;
    }
    out
}

fn wiki_embed_for_preview(target: &str, label: &str, files: &[(String, String)]) -> String {
    let href = wiki_href(target);
    let header = format!("[{label}]({href})");
    let (note, heading) = split_wikilink_target(target);
    let Some(path) = resolve_wikilink(note, files) else {
        return header;
    };
    let Ok(text) = read_text(Path::new(path)) else {
        return header;
    };
    let excerpt = note_excerpt(&text, heading);
    let mut out = String::from("\n\n> [!quote] ");
    out.push_str(&header);
    out.push('\n');
    if excerpt.is_empty() {
        out.push_str(">\n\n");
        return out;
    }
    for line in excerpt.lines() {
        out.push_str("> ");
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    out
}

fn note_excerpt(body: &str, heading: Option<&str>) -> String {
    let body = skip_yaml_frontmatter(body);
    let mut lines = body.lines();
    if let Some(heading) = heading {
        let want = heading_slug(heading);
        let mut found = false;
        for line in lines.by_ref() {
            if let Some(text) = atx_heading_text(line) {
                if text.eq_ignore_ascii_case(heading) || heading_slug(text) == want {
                    found = true;
                    break;
                }
            }
        }
        if !found {
            return String::new();
        }
    }
    let mut out = String::new();
    let mut kept = 0usize;
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("![[") {
            continue;
        }
        if kept >= 8 {
            break;
        }
        let line = strip_task_marker(line);
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line.trim_end());
        kept += 1;
    }
    out
}

fn skip_yaml_frontmatter(body: &str) -> &str {
    let rest = match body.strip_prefix("---\n") {
        Some(rest) => rest,
        None => match body.strip_prefix("---\r\n") {
            Some(rest) => rest,
            None => return body,
        },
    };
    if let Some(end) = rest.find("\n---") {
        let after = &rest[end + 4..];
        return after
            .strip_prefix('\n')
            .or_else(|| after.strip_prefix("\r\n"))
            .unwrap_or(after);
    }
    body
}

fn strip_task_marker(line: &str) -> String {
    let mut s = line.to_string();
    for marker in ["- [ ] ", "- [x] ", "- [X] "] {
        if let Some(i) = s.find(marker) {
            s.replace_range(i..i + marker.len(), "- ");
            break;
        }
    }
    s
}

fn preview_markdown_in(body: &str, files: &[(String, String)]) -> String {
    highlights_for_preview(&wikilinks_for_preview_in(body, files))
}

fn wiki_href(target: &str) -> String {
    let (note, heading) = split_wikilink_target(target);
    let mut href = format!("wiki:///{}", percent_encode_wiki(note));
    if let Some(heading) = heading {
        href.push('#');
        href.push_str(&percent_encode_wiki(heading));
    }
    href
}

fn parse_wiki_href(url: &str) -> Option<(String, Option<String>)> {
    let rest = url.strip_prefix("wiki:///")?;
    let (note, heading) = split_wikilink_target(rest);
    Some((
        percent_decode_wiki(note),
        heading.map(percent_decode_wiki).filter(|s| !s.is_empty()),
    ))
}

fn percent_encode_wiki(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode_wiki(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn wiki_link_tooltip(url: &str, entity: &WeakEntity<KnowledgePane>, cx: &App) -> String {
    let Some((note, heading)) = parse_wiki_href(url) else {
        return url.to_string();
    };
    let Some(view) = entity.upgrade() else {
        return url.to_string();
    };
    let this = view.read(cx);
    let heading_s = heading
        .as_deref()
        .map(|h| format!(" → {h}"))
        .unwrap_or_default();
    let resolved = if note.is_empty() {
        this.current.clone()
    } else {
        resolve_wikilink(&note, &this.files).map(str::to_string)
    };
    match resolved {
        Some(path) => {
            let rel = this
                .files
                .iter()
                .find(|(abs, _)| abs == &path)
                .map(|(_, rel)| rel.as_str())
                .unwrap_or(path.as_str());
            format!("{rel}{heading_s}")
        }
        None => {
            if note.is_empty() {
                format!("未找到{heading_s}")
            } else {
                format!("未找到：{note}{heading_s}")
            }
        }
    }
}

fn markdown_heading_range(markdown: &str, fragment: &str) -> Option<std::ops::Range<usize>> {
    let want = fragment.trim();
    if want.is_empty() {
        return None;
    }
    let want_slug = heading_slug(want);
    let mut start = 0usize;
    while start <= markdown.len() {
        let rest = &markdown[start..];
        let nl = rest.find('\n').unwrap_or(rest.len());
        let line = rest[..nl].strip_suffix('\r').unwrap_or(&rest[..nl]);
        if let Some(text) = atx_heading_text(line) {
            if text.eq_ignore_ascii_case(want) || heading_slug(text) == want_slug {
                return Some(start..start + line.len());
            }
        }
        if nl == rest.len() {
            break;
        }
        start += nl + 1;
    }
    None
}

fn atx_heading_text(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = &t[hashes..];
    let rest = after
        .strip_prefix(' ')
        .or_else(|| after.strip_prefix('\t'))?;
    Some(rest.trim_end_matches('#').trim())
}

fn heading_slug(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.trim().chars() {
        if ch.is_whitespace() || ch == '_' {
            if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        } else if ch.is_alphanumeric() || ch == '-' {
            for c in ch.to_lowercase() {
                out.push(c);
            }
            prev_dash = ch == '-';
        }
    }
    out.trim_matches('-').to_string()
}

/// Obsidian `==highlight==` is not CommonMark; render it as `<mark>`.
fn highlights_for_preview(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut i = 0usize;
    let mut in_fence = false;
    while i < bytes.len() {
        if (i == 0 || bytes[i - 1] == b'\n') && body[i..].starts_with("```") {
            in_fence = !in_fence;
            out.push_str("```");
            i += 3;
            continue;
        }
        if in_fence {
            let ch = body[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if bytes[i] == b'`' {
            out.push('`');
            i += 1;
            while i < bytes.len() && bytes[i] != b'`' && bytes[i] != b'\n' {
                let ch = body[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
            if i < bytes.len() && bytes[i] == b'`' {
                out.push('`');
                i += 1;
            }
            continue;
        }
        if body[i..].starts_with("==")
            && let Some(rel) = body[i + 2..].find("==")
        {
            let inner = &body[i + 2..i + 2 + rel];
            if !inner.is_empty() && !inner.contains('\n') {
                out.push_str("<mark color=\"#ffa000\">");
                out.push_str(&escape_html(inner));
                out.push_str("</mark>");
                i += 4 + rel;
                continue;
            }
        }
        let ch = body[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn task_checkbox_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let indent = content.len() - content.trim_start().len();
        let trimmed = &content[indent..];
        let rest = trimmed.as_bytes();
        let mut j = 0usize;
        let listed = if !rest.is_empty() && matches!(rest[0], b'*' | b'-' | b'+') {
            j = 1;
            true
        } else if rest.first().is_some_and(u8::is_ascii_digit) {
            while j < rest.len() && rest[j].is_ascii_digit() {
                j += 1;
            }
            if j < rest.len() && matches!(rest[j], b'.' | b')') {
                j += 1;
                true
            } else {
                false
            }
        } else {
            false
        };
        if listed {
            while j < rest.len() && (rest[j] == b' ' || rest[j] == b'\t') {
                j += 1;
            }
            if j + 2 < rest.len()
                && rest[j] == b'['
                && matches!(rest[j + 1], b' ' | b'x' | b'X')
                && rest[j + 2] == b']'
            {
                let start = offset + indent + j;
                ranges.push(start..start + 3);
            }
        }
        offset += line.len();
    }
    ranges
}

fn apply_preview_task_toggle(
    source: &str,
    preview: &str,
    marker: std::ops::Range<usize>,
    checked: bool,
) -> Option<String> {
    let replacement = if checked { "[x]" } else { "[ ]" };
    let preview_ranges = task_checkbox_ranges(preview);
    let index = preview_ranges.iter().position(|range| range == &marker)?;
    let source_range = task_checkbox_ranges(source).into_iter().nth(index)?;
    let old = source.get(source_range.clone())?;
    if old != "[ ]" && !old.eq_ignore_ascii_case("[x]") {
        return None;
    }
    let mut next = String::with_capacity(source.len());
    next.push_str(&source[..source_range.start]);
    next.push_str(replacement);
    next.push_str(&source[source_range.end..]);
    Some(next)
}

fn kb_toggle_task(
    entity: &WeakEntity<KnowledgePane>,
    event: &TaskToggleEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(view) = entity.upgrade() else {
        return;
    };
    view.update(cx, |this, cx| {
        let source = this.editor.read(cx).value().to_string();
        let preview = this.preview_source(&source);
        let Some(next) =
            apply_preview_task_toggle(&source, &preview, event.marker_range(), event.checked())
        else {
            return;
        };
        this.editor.update(cx, |input, cx| {
            input.set_value(&next, window, cx);
        });
        this.save_current(&next, cx);
        this.sync_preview(cx);
        cx.notify();
    });
}

/// 外部改过同一文件时，把手上这版存成同目录的 `*.conflict-<时间戳>.md`，
/// 不直接覆盖别人的修改。
fn conflict_path(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "note".into());
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "md".into());
    let stamp = format_local_stamp(now_ms());
    path.with_file_name(format!("{stem}.conflict-{stamp}.{ext}"))
}

fn markdown_image_dest(target: &str) -> String {
    if target.contains([' ', '(', ')', '<', '>']) {
        format!("<{}>", target.replace('>', "%3E"))
    } else {
        target.to_string()
    }
}

fn kb_preview_image_source(
    uri: &str,
    note_dir: Option<&Path>,
    lib_root: Option<&Path>,
    files: &[(String, String)],
) -> gpui::ImageSource {
    let uri = uri.trim();
    if uri.starts_with("data:")
        || uri.starts_with("http://")
        || uri.starts_with("https://")
        || uri.starts_with("wiki:///")
    {
        return gpui::SharedUri::from(uri.to_string()).into();
    }
    if let Some(path) = file_uri_to_path(uri) {
        return gpui::ImageSource::from(path);
    }
    if let Some(path) = resolve_preview_image_path(uri, note_dir, lib_root, files) {
        return gpui::ImageSource::from(path);
    }
    gpui::SharedUri::from(uri.to_string()).into()
}

fn resolve_preview_image_path(
    uri: &str,
    note_dir: Option<&Path>,
    lib_root: Option<&Path>,
    files: &[(String, String)],
) -> Option<PathBuf> {
    let decoded = image_ref(uri)?;
    let raw = PathBuf::from(&decoded);
    if raw.is_absolute() {
        return Some(raw);
    }
    // A leading slash is vault-root relative. Path::join would treat it as a
    // drive root on Windows and drop the library path.
    let vault_abs = decoded.starts_with('/');
    let rel = decoded.trim_start_matches('/');
    if rel.is_empty() {
        return None;
    }
    if !vault_abs {
        if let Some(path) = note_dir.and_then(|dir| existing_file(&join_relative(dir, rel))) {
            return Some(path);
        }
    }
    // `..` is relative to the note. Applying it to the library root walks out of the vault.
    if !rel.split('/').any(|part| part == "..") {
        if let Some(path) = lib_root.and_then(|root| existing_file(&join_relative(root, rel))) {
            return Some(path);
        }
    }
    lookup_library_image(rel, files)
}

fn image_ref(uri: &str) -> Option<String> {
    let trimmed = uri
        .trim()
        .trim_matches(|c| matches!(c, '<' | '>' | '"' | '\''));
    let without_suffix = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let decoded = percent_decode_path(without_suffix).replace('\\', "/");
    let mut rel = decoded.trim();
    while let Some(rest) = rel.strip_prefix("./") {
        rel = rest;
    }
    if rel.is_empty() {
        None
    } else {
        Some(rel.to_string())
    }
}

fn join_relative(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            path.pop();
            continue;
        }
        path.push(part);
    }
    path
}

fn existing_file(path: &Path) -> Option<PathBuf> {
    path.is_file().then(|| path.to_path_buf())
}

fn lookup_library_image(rel: &str, files: &[(String, String)]) -> Option<PathBuf> {
    let want = normalize_image_rel(rel);
    if want.is_empty() {
        return None;
    }
    let bare = !want.contains('/');
    let mut by_name = None;
    for (abs, relative) in files {
        if Path::new(abs)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| !is_image_extension(ext))
        {
            continue;
        }
        let rel_norm = normalize_image_rel(relative);
        if rel_norm == want {
            return Some(PathBuf::from(abs));
        }
        if bare && rel_norm.rsplit('/').next() == Some(want.as_str()) && by_name.is_none() {
            by_name = Some(PathBuf::from(abs));
        }
    }
    by_name
}

fn normalize_image_rel(path: &str) -> String {
    let mut rel = path.replace('\\', "/");
    while let Some(rest) = rel.strip_prefix("./") {
        rel = rest.to_string();
    }
    rel.trim_matches('/').to_ascii_lowercase()
}

fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file:")?;
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let rest = rest
        .strip_prefix("localhost")
        .or_else(|| rest.strip_prefix("LOCALHOST"))
        .unwrap_or(rest);
    let decoded = percent_decode_path(rest);
    if decoded.is_empty() {
        return None;
    }
    #[cfg(windows)]
    {
        let trimmed = decoded.trim_start_matches('/');
        if trimmed.chars().nth(1) == Some(':') {
            return Some(PathBuf::from(trimmed));
        }
    }
    Some(PathBuf::from(decoded))
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(value) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(value);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn build_kb_tree(entries: &[(String, String, Option<String>)]) -> Vec<KbTreeNode> {
    let mut roots = Vec::new();
    for (path, relative, snippet) in entries {
        let parts: Vec<&str> = relative
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        insert_kb_node(&mut roots, &parts, path, "", snippet.clone());
    }
    sort_kb_tree(&mut roots);
    roots
}

fn insert_kb_node(
    nodes: &mut Vec<KbTreeNode>,
    parts: &[&str],
    path: &str,
    parent_key: &str,
    snippet: Option<String>,
) {
    let name = parts[0];
    let key = if parent_key.is_empty() {
        name.to_string()
    } else {
        format!("{parent_key}/{name}")
    };
    if parts.len() == 1 {
        if let Some(existing) = nodes
            .iter_mut()
            .find(|node| node.file_path.is_some() && node.name == name)
        {
            if snippet.is_some() {
                existing.snippet = snippet;
            }
            return;
        }
        nodes.push(KbTreeNode {
            name: name.to_string(),
            key,
            file_path: Some(path.to_string()),
            snippet,
            children: Vec::new(),
        });
        return;
    }
    if let Some(index) = nodes
        .iter()
        .position(|node| node.file_path.is_none() && node.name == name)
    {
        let dir_key = nodes[index].key.clone();
        insert_kb_node(
            &mut nodes[index].children,
            &parts[1..],
            path,
            &dir_key,
            snippet,
        );
        return;
    }
    let mut dir = KbTreeNode {
        name: name.to_string(),
        key: key.clone(),
        file_path: None,
        snippet: None,
        children: Vec::new(),
    };
    insert_kb_node(&mut dir.children, &parts[1..], path, &key, snippet);
    nodes.push(dir);
}

fn sort_kb_tree(nodes: &mut [KbTreeNode]) {
    nodes.sort_by(|a, b| {
        a.file_path
            .is_some()
            .cmp(&b.file_path.is_some())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    for node in nodes.iter_mut() {
        sort_kb_tree(&mut node.children);
    }
}

/// 文件树的一行（已按展开状态摊平）。
#[derive(Clone)]
struct KbTreeRow {
    depth: usize,
    key: String,
    name: String,
    is_dir: bool,
    /// 目录是否展开（文件恒为 false）。
    open: bool,
    file_path: Option<String>,
    snippet: Option<String>,
}

/// 把树按「当前展开了哪些目录」摊平成行。
///
/// 原来 `kb_tree_rows` 边递归边构造元素，库上千篇时每次 notify 都要把可见行
/// 全部重建成元素；摊平后只有行数据，虚拟列表只构造视口内的那几行。
fn flatten_kb_tree(
    nodes: &[KbTreeNode],
    depth: usize,
    force_open: bool,
    expanded: &HashSet<String>,
    out: &mut Vec<KbTreeRow>,
) {
    for node in nodes {
        let is_dir = node.file_path.is_none();
        let open = is_dir && (force_open || expanded.contains(&node.key));
        out.push(KbTreeRow {
            depth,
            key: node.key.clone(),
            name: node.name.clone(),
            is_dir,
            open,
            file_path: node.file_path.clone(),
            snippet: node.snippet.clone(),
        });
        if open {
            flatten_kb_tree(&node.children, depth + 1, force_open, expanded, out);
        }
    }
}

/// 渲染文件树的一行。点击目录收起/展开，点击文件打开并跳到筛选命中。
fn kb_tree_row_element(
    row: &KbTreeRow,
    current: Option<&str>,
    find_query: Option<&str>,
    accent: Hsla,
    muted: Hsla,
    radius: Pixels,
    entity: &WeakEntity<KnowledgePane>,
) -> AnyElement {
    let active = row.file_path.as_deref() == current;
    let label = if row.is_dir {
        format!("{} {}", if row.open { "▾" } else { "▸" }, row.name)
    } else {
        row.name.clone()
    };
    let is_dir = row.is_dir;
    let key = row.key.clone();
    let file_path = row.file_path.clone();
    let row_entity = entity.clone();
    let query_for_click = find_query.map(str::to_string);
    v_flex()
        .id(SharedString::from(format!("kb-tree-{}", row.key)))
        .gap_0p5()
        .py_1()
        .pr_2()
        .pl(px(8. + row.depth as f32 * 14.))
        .rounded(radius)
        .text_xs()
        .overflow_x_hidden()
        .when(active, |row| row.bg(accent))
        .hover(|row| row.bg(accent))
        .cursor_pointer()
        .child(
            div()
                .w_full()
                .overflow_x_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(is_dir, |name| name.text_color(muted))
                .child(label),
        )
        .when_some(row.snippet.clone(), |col, snippet| {
            col.child(
                div()
                    .w_full()
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_xs()
                    .text_color(muted)
                    .child(snippet),
            )
        })
        .on_click(move |_, window, app| {
            let Some(view) = row_entity.upgrade() else {
                return;
            };
            if let Some(path) = file_path.clone() {
                let query = query_for_click.clone();
                view.update(app, |this, cx| {
                    this.open_file(&path, window, cx);
                    if let Some(query) = query.filter(|q| !q.trim().is_empty()) {
                        this.find.update(cx, |input, cx| {
                            input.set_value(query, window, cx);
                        });
                        this.find_next(window, cx);
                    }
                });
            } else {
                let key = key.clone();
                view.update(app, |this, cx| {
                    if !this.expanded.remove(&key) {
                        this.expanded.insert(key);
                    }
                    // 展开状态变了：本帧就要按新状态摊平，不能等到下次 notify。
                    this.tree_flat_sig.clear();
                    cx.notify();
                });
            }
        })
        .into_any_element()
}

fn ensure_file_tree(pane: &mut KnowledgePane, filter_raw: &str, filter: &str, filtering: bool) {
    let sig = format!("{}\n{}", pane.listing_rev, filter_raw.trim());
    if pane.tree_sig == sig {
        return;
    }
    let entries: Vec<(String, String, Option<String>)> = if !filtering {
        pane.files
            .iter()
            .map(|(path, relative)| (path.clone(), relative.clone(), None))
            .collect()
    } else if filter.chars().count() >= 2 && pane.filter_query == filter_raw.trim() {
        if pane.filter_hits.is_empty() {
            pane.files
                .iter()
                .filter(|(_, relative)| relative.to_lowercase().contains(filter))
                .map(|(path, relative)| (path.clone(), relative.clone(), None))
                .collect()
        } else {
            pane.filter_hits.clone()
        }
    } else {
        pane.files
            .iter()
            .filter(|(_, relative)| relative.to_lowercase().contains(filter))
            .map(|(path, relative)| (path.clone(), relative.clone(), None))
            .collect()
    };
    pane.tree_nodes = build_kb_tree(&entries);
    pane.tree_sig = sig;
}

impl KnowledgePane {
    /// 按当前展开集合 / 筛选状态摊平文件树。树内容、展开项、筛选都没变就直接返回。
    fn ensure_tree_rows(&mut self, force_open: bool) {
        let mut keys: Vec<&str> = self.expanded.iter().map(String::as_str).collect();
        keys.sort_unstable();
        let sig = format!(
            "{}\u{1f}{}\u{1f}{}",
            self.tree_sig,
            force_open,
            keys.join("\u{1f}")
        );
        if sig == self.tree_flat_sig {
            return;
        }
        let mut rows = Vec::with_capacity(self.tree_nodes.len());
        flatten_kb_tree(&self.tree_nodes, 0, force_open, &self.expanded, &mut rows);
        self.tree_rows = Rc::new(rows);
        self.tree_flat_sig = sig;
    }

    /// 选中的文件变了就把它露出来；文件在收起的目录里时先展开父目录链，
    /// 否则树里根本没有这一行。返回是否发生了新的定位请求。
    fn reveal_current_file(&mut self) -> bool {
        let Some(current) = self.current.clone() else {
            self.revealed_current = None;
            return false;
        };
        if self.revealed_current.as_deref() == Some(current.as_str()) {
            return false;
        }
        self.revealed_current = Some(current.clone());
        let Some((_, relative)) = self.files.iter().find(|(abs, _)| abs == &current) else {
            return false;
        };
        let parts: Vec<&str> = relative
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() < 2 {
            return true;
        }
        let mut changed = false;
        let mut key = String::new();
        for part in &parts[..parts.len() - 1] {
            if !key.is_empty() {
                key.push('/');
            }
            key.push_str(part);
            if self.expanded.insert(key.clone()) {
                changed = true;
            }
        }
        if changed {
            self.tree_flat_sig.clear();
        }
        true
    }

    /// 行数变了才 `reset`：`reset` 要重新测量所有行。
    fn sync_tree_list_len(&mut self, len: usize) {
        if self.tree_list_len != len {
            self.tree_list.reset(len);
            self.tree_list_len = len;
        }
    }
}

impl Render for KnowledgePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::frame_trace::frame_tick("knowledge");
        let pending = self.state.with(|s| s.kb_current_file.clone());
        if let Some(path) = pending {
            if self.current.as_deref() != Some(path.as_str()) {
                self.open_file(&path, window, cx);
            }
        }
        let pending_query = self.state.with_mut(|s| s.kb_pending_query.take());
        if let Some(query) = pending_query {
            self.find.update(cx, |input, cx| {
                input.set_value(query, window, cx);
            });
            self.find_next(window, cx);
        }
        let filter_raw = self.filter.read(cx).value().to_string();
        let filter = filter_raw.trim().to_lowercase();
        let filtering = !filter.is_empty();
        ensure_file_tree(self, &filter_raw, &filter, filtering);
        let entity = cx.weak_entity();
        let current = self.current.clone();
        let find_query = filtering
            .then_some(filter_raw.trim())
            .filter(|q| !q.is_empty())
            .map(str::to_string);
        let reveal_current = self.reveal_current_file();
        self.ensure_tree_rows(filtering);
        let tree_rows = self.tree_rows.clone();
        let library_label = self.library_label();
        let library_roots = self.library_roots();
        let current_root = self.root().map(|p| p.to_string_lossy().into_owned());
        if self.outgoing_dirty {
            let text = self.editor.read(cx).value().to_string();
            self.refresh_doc_cache(&text);
        }
        let line_count = self.doc_lines;
        let char_count = self.doc_chars;
        let save_status = self.save_status.clone();
        let mode = self.mode;
        let replace_status = self.replace_status.clone();
        let preview_zoom = self.preview_zoom;
        let table_wrap = self.table_wrap;
        let find_open = self.find_open;
        let files_truncated = self.files_truncated;
        let find_word = self.find_word;
        let find_case = self.find_case;
        let find_regex = self.find_regex;
        let muted = cx.theme().muted_foreground;
        let border = style::hairline(cx);
        let popover = style::card(cx);
        let popover_fg = cx.theme().popover_foreground;

        div()
            .size_full()
            .on_action(cx.listener(|this, _: &FindNote, window, cx| this.open_find(window, cx)))
            .on_action(cx.listener(|this, _: &CloseFind, _, cx| this.close_find(cx)))
            .on_action(cx.listener(|this, _: &SaveNote, _, cx| this.flush_pending(cx)))
            .on_action(cx.listener(|this, _: &SetModeLive, _, cx| {
                this.set_mode(KbMode::Live, cx)
            }))
            .on_action(cx.listener(|this, _: &SetModeSource, _, cx| {
                this.set_mode(KbMode::Source, cx)
            }))
            .on_action(cx.listener(|this, _: &SetModePreview, _, cx| {
                this.set_mode(KbMode::Preview, cx)
            }))
            .on_action(cx.listener(|this, _: &CycleMode, _, cx| {
                let next = this.mode.next();
                this.set_mode(next, cx)
            }))
            .on_action(cx.listener(|this, _: &LocateSource, _, cx| {
                this.locate_source_from_preview(cx)
            }))
            .child(
        h_flex()
            .size_full()
            .child(
                v_flex()
                    .w(px(280.))
                    .h_full()
                    .border_r_1()
                    .border_color(border)
                    .bg(cx.theme().sidebar)
                    .p_3()
                    .gap_2()
                    .child({
                        let lib = Button::new("kb-lib")
                            .small()
                            .outline()
                            .w_full()
                            .icon(IconName::Folder)
                            .label(library_label);
                        if library_roots.is_empty() {
                            lib.on_click(cx.listener(|this, _, _, cx| this.add_root(cx)))
                                .into_any_element()
                        } else {
                            let pane = entity.clone();
                            let roots = library_roots.clone();
                            let active = current_root.clone();
                            lib.dropdown_menu(move |menu, _, _| {
                                let mut menu = menu;
                                for root in roots.iter() {
                                    let pane = pane.clone();
                                    let path = root.clone();
                                    let name = Path::new(root)
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .filter(|n| !n.is_empty())
                                        .unwrap_or_else(|| root.clone());
                                    menu = menu.item(
                                        PopupMenuItem::new(name)
                                            .checked(active.as_deref() == Some(path.as_str()))
                                            .on_click(move |_, _window, app| {
                                                if let Some(view) = pane.upgrade() {
                                                    let path = path.clone();
                                                    view.update(app, |this, cx| {
                                                        this.switch_root(path, cx);
                                                    });
                                                }
                                            }),
                                    );
                                }
                                let pane_add = pane.clone();
                                menu.separator().item(
                                    PopupMenuItem::new("添加库…").on_click(move |_, _window, app| {
                                        if let Some(view) = pane_add.upgrade() {
                                            view.update(app, |this, cx| this.add_root(cx));
                                        }
                                    }),
                                )
                            })
                            .into_any_element()
                        }
                    })
                    .child(Input::new(&self.filter).cleanable(true))
                    .when(files_truncated, |col| {
                        col.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!(
                                    "库里文件超过 {KB_FILE_LIMIT} 篇，只列出前 {KB_FILE_LIMIT} 篇；链接解析与搜索也只覆盖这部分"
                                )),
                        )
                    })
                    .child(if tree_rows.is_empty() {
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(if filtering {
                                "没有匹配的文件"
                            } else {
                                "库中没有可打开的文件"
                            })
                            .into_any_element()
                    } else {
                        // 文件树走虚拟列表：库上千篇时只构造视口内的行。
                        self.sync_tree_list_len(tree_rows.len());
                        if reveal_current
                            && let Some(ix) = tree_rows.iter().position(|row| {
                                row.file_path.as_deref() == current.as_deref()
                            })
                        {
                            self.tree_list.scroll_to_reveal_item(ix);
                            // 目标行可能还没测量过，第二帧按真实行高再对一次。
                            cx.defer_in(window, move |this, _, _| {
                                this.tree_list.scroll_to_reveal_item(ix);
                            });
                        }
                        let row_entity = entity.clone();
                        let row_current = current.clone();
                        let row_find = find_query.clone();
                        let accent = cx.theme().accent;
                        let radius = cx.theme().radius;
                        let rows = tree_rows.clone();
                        gpui_kit::list(self.tree_list.clone(), move |ix, _window, _cx| {
                            match rows.get(ix) {
                                Some(row) => kb_tree_row_element(
                                    row,
                                    row_current.as_deref(),
                                    row_find.as_deref(),
                                    accent,
                                    muted,
                                    radius,
                                    &row_entity,
                                ),
                                None => div().into_any_element(),
                            }
                        })
                        .flex_1()
                        .min_h_0()
                        .into_any_element()
                    }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .p_3()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .justify_end()
                            .child(
                                // 三段切换，对应 winc 标签栏右端的 Source / Split / Preview。
                                TabBar::new("kb-mode-switch")
                                    .segmented()
                                    .selected_index(match mode {
                                        KbMode::Live => 0,
                                        KbMode::Source => 1,
                                        KbMode::Preview => 2,
                                    })
                                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                        let mode = match *ix {
                                            0 => KbMode::Live,
                                            1 => KbMode::Source,
                                            _ => KbMode::Preview,
                                        };
                                        this.set_mode(mode, cx);
                                    }))
                                    .child(Tab::new().label("分栏"))
                                    .child(Tab::new().label("源码"))
                                    .child(Tab::new().label("预览")),
                            )
                            .child(
                                Button::new("kb-find-toggle")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Search)
                                    .tooltip("查找 (Ctrl+F)")
                                    .selected(find_open)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.find_open {
                                            this.close_find(cx);
                                        } else {
                                            this.open_find(window, cx);
                                        }
                                    })),
                            )
                            .child({
                                let pane = entity.clone();
                                let path = current.clone();
                                Button::new("kb-more")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Ellipsis)
                                    .tooltip("更多")
                                    .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                                        let pane_live = pane.clone();
                                        let pane_source = pane.clone();
                                        let pane_preview = pane.clone();
                                        let pane_new = pane.clone();
                                        let reveal_path = path.clone();
                                        let can_create = current_root.is_some();
                                        menu.item(
                                            PopupMenuItem::new("分栏预览 (Ctrl+1)")
                                                .checked(mode == KbMode::Live)
                                                .on_click(move |_, _window, app| {
                                                    if let Some(view) = pane_live.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.set_mode(KbMode::Live, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("仅源码 (Ctrl+2)")
                                                .checked(mode == KbMode::Source)
                                                .on_click(move |_, _window, app| {
                                                    if let Some(view) = pane_source.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.set_mode(KbMode::Source, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("仅预览 (Ctrl+3)")
                                                .checked(mode == KbMode::Preview)
                                                .on_click(move |_, _window, app| {
                                                    if let Some(view) = pane_preview.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.set_mode(KbMode::Preview, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .separator()
                                        .item(
                                            PopupMenuItem::new("新建笔记")
                                                .disabled(!can_create)
                                                .on_click(move |_, window, app| {
                                                    if let Some(view) = pane_new.upgrade() {
                                                        view.update(app, |this, cx| {
                                                            this.new_md(window, cx)
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("在资源管理器中显示")
                                                .disabled(reveal_path.is_none())
                                                .on_click(move |_, _, cx| {
                                                    if let Some(path) = reveal_path.as_ref() {
                                                        cx.reveal_path(Path::new(path));
                                                    }
                                                }),
                                        )
                                    })
                            }),
                    )
                    .when(current.is_none(), |col| {
                        col.child(
                            div()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .child(
                                    v_flex()
                                        .gap_3()
                                        .items_center()
                                        .max_w(px(320.))
                                        .child(
                                            Icon::new(IconName::BookOpen)
                                                .size(px(40.))
                                                .text_color(muted),
                                        )
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .child("选择或新建一篇笔记"),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(muted)
                                                .text_center()
                                                .child(
                                                    "左侧可折叠目录并检索正文；Ctrl+F 查找替换；[[笔记名]] 会出现在底栏。",
                                                ),
                                        )
                                        .child(
                                            Button::new("kb-empty-new")
                                                .primary()
                                                .icon(IconName::Plus)
                                                .label("新建 Markdown")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.new_md(window, cx);
                                                })),
                                        ),
                                ),
                        )
                    })
                    .when(current.is_some(), |col| {
                        col.child({
                            let entity = entity.clone();
                            let editor = match mode {
                                KbMode::Live => {
                                    h_resizable("kb-live")
                                        .child(resizable_panel().child(kb_surface(
                                            cx,
                                            "Markdown 源码",
                                            self.kb_source_editor(cx),
                                        )))
                                        .child(resizable_panel().child(kb_surface(
                                            cx,
                                            "渲染预览",
                                            self.kb_preview(&entity, cx),
                                        )))
                                        .into_any_element()
                                }
                                KbMode::Source => div()
                                    .size_full()
                                    .child(kb_surface(
                                        cx,
                                        "Markdown 源码",
                                        self.kb_source_editor(cx),
                                    ))
                                    .into_any_element(),
                                KbMode::Preview => div()
                                    .size_full()
                                    .child(kb_surface(
                                        cx,
                                        "渲染预览",
                                        self.kb_preview(&entity, cx),
                                    ))
                                    .into_any_element()
                            };
                            div()
                                .flex_1()
                                .relative()
                                .overflow_hidden()
                                .child(editor)
                                .when(find_open, |wrap| {
                                    wrap.child(
                                        v_flex()
                                            .absolute()
                                            .top_2()
                                            .right_2()
                                            .w(px(420.))
                                            .p_2()
                                            .gap_1p5()
                                            .rounded(cx.theme().radius)
                                            .border_1()
                                            .border_color(border)
                                            .bg(popover)
                                            .text_color(popover_fg)
                                            .shadow_md()
                                            .child(
                                                h_flex()
                                                    .gap_1()
                                                    .items_center()
                                                    .child(Input::new(&self.find).cleanable(true).flex_1())
                                                    .child({
                                                        let pane = entity.clone();
                                                        Toggle::new("kb-find-word")
                                                            .ghost()
                                                            .xsmall()
                                                            .label("W")
                                                            .tooltip("全词匹配")
                                                            .checked(find_word)
                                                            .on_click(move |checked, _, app| {
                                                                if let Some(view) = pane.upgrade() {
                                                                    view.update(app, |this, cx| {
                                                                        this.find_word = *checked;
                                                                        this.sync_editor_search(cx);
                                                                    });
                                                                }
                                                            })
                                                    })
                                                    .child({
                                                        let pane = entity.clone();
                                                        Toggle::new("kb-find-case")
                                                            .ghost()
                                                            .xsmall()
                                                            .label("Aa")
                                                            .tooltip("区分大小写")
                                                            .checked(find_case)
                                                            .on_click(move |checked, _, app| {
                                                                if let Some(view) = pane.upgrade() {
                                                                    view.update(app, |this, cx| {
                                                                        this.find_case = *checked;
                                                                        this.sync_editor_search(cx);
                                                                    });
                                                                }
                                                            })
                                                    })
                                                    .child({
                                                        let pane = entity.clone();
                                                        Toggle::new("kb-find-regex")
                                                            .ghost()
                                                            .xsmall()
                                                            .label("*")
                                                            .tooltip("正则表达式")
                                                            .checked(find_regex)
                                                            .on_click(move |checked, _, app| {
                                                                if let Some(view) = pane.upgrade() {
                                                                    view.update(app, |this, cx| {
                                                                        this.find_regex = *checked;
                                                                        this.sync_editor_search(cx);
                                                                    });
                                                                }
                                                            })
                                                    }),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1()
                                                    .items_center()
                                                    .child(Input::new(&self.replace).cleanable(true).flex_1())
                                                    .child(
                                                        Button::new("kb-find-prev")
                                                            .xsmall()
                                                            .outline()
                                                            .label("上一处")
                                                            .on_click(cx.listener(|this, _, window, cx| {
                                                                this.find_prev(window, cx);
                                                            })),
                                                    )
                                                    .child(
                                                        Button::new("kb-find-go")
                                                            .xsmall()
                                                            .outline()
                                                            .label("查找")
                                                            .tooltip("下一处；Enter 下一处，Shift+Enter 上一处")
                                                            .on_click(cx.listener(|this, _, window, cx| {
                                                                this.find_next(window, cx);
                                                            })),
                                                    )
                                                    .child(
                                                        Button::new("kb-repl")
                                                            .xsmall()
                                                            .outline()
                                                            .label("替换")
                                                            .on_click(cx.listener(|this, _, window, cx| {
                                                                this.replace_once(window, cx);
                                                            })),
                                                    )
                                                    .child(
                                                        Button::new("kb-repl-all")
                                                            .xsmall()
                                                            .primary()
                                                            .label("全部替换")
                                                            .on_click(cx.listener(|this, _, window, cx| {
                                                                this.replace_all(window, cx);
                                                            })),
                                                    ),
                                            )
                                            .when(!replace_status.is_empty(), |box_| {
                                                box_.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(muted)
                                                        .child(replace_status.clone()),
                                                )
                                            }),
                                    )
                                })
                                .into_any_element()
                        })
                        .child({
                            let cur = current.clone().unwrap();
                            self.ensure_backlinks(&cur, cx);
                            let outgoing = self.outgoing_cache.clone();
                            let backs = self.backlink_hits.clone();
                            let out_n = outgoing.len();
                            let back_n = backs.len();
                            let entity = entity.clone();
                            StatusBar::new()
                                .left(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .overflow_x_hidden()
                                        .child(
                                            div().text_xs().text_color(muted).child(format!(
                                                "{line_count} 行 · {char_count} 字 · 出链 {out_n} · 反向 {back_n}"
                                            )),
                                        )
                                        .when(!save_status.is_empty(), |row| {
                                            row.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(if save_status.starts_with("已保存") {
                                                        muted
                                                    } else {
                                                        cx.theme().warning
                                                    })
                                                    .child(save_status.clone()),
                                            )
                                        })


                                        .children(outgoing.into_iter().enumerate().map(|(i, (label, path))| {
                                            let entity = entity.clone();
                                            let resolved = path.clone();
                                            Button::new(SharedString::from(format!("wiki-out-{i}")))
                                                .xsmall()
                                                .ghost()
                                                .label(if path.is_some() {
                                                    format!("→ [[{label}]]")
                                                } else {
                                                    format!("→ [[{label}]] ?")
                                                })
                                                .disabled(path.is_none())
                                                .on_click(move |_, window, app| {
                                                    if let (Some(p), Some(e)) = (resolved.as_ref(), entity.upgrade()) {
                                                        let p = p.clone();
                                                        e.update(app, |this, cx| this.open_file(&p, window, cx));
                                                    }
                                                })
                                        }))
                                        .children(backs.into_iter().enumerate().map(|(i, (path, rel))| {
                                            let entity = entity.clone();
                                            Button::new(SharedString::from(format!("wiki-back-{i}")))
                                                .xsmall()
                                                .ghost()
                                                .label(format!("← {rel}"))
                                                .on_click(move |_, window, app| {
                                                    if let Some(e) = entity.upgrade() {
                                                        let p = path.clone();
                                                        e.update(app, |this, cx| this.open_file(&p, window, cx));
                                                    }
                                                })
                                        })),
                                )
                                .when(matches!(mode, KbMode::Live | KbMode::Preview), |bar| {
                                    bar.right(
                                        Button::new("kb-zoom")
                                            .ghost()
                                            .xsmall()
                                            .label(format!("预览 {:.0}%", preview_zoom * 100.))
                                            .on_click(cx.listener(|this, _, _, cx| this.cycle_preview_zoom(cx))),
                                    )
                                    .right(
                                        Button::new("kb-locate")
                                            .ghost()
                                            .xsmall()
                                            .label("定位源码")
                                            .tooltip("把预览里选中的位置对应到源码 (Ctrl+Shift+E)")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.locate_source_from_preview(cx)
                                            })),
                                    )
                                    .right(
                                        Button::new("kb-table")
                                            .ghost()
                                            .xsmall()
                                            .label(if table_wrap { "表格：换行" } else { "表格：横滚" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.table_wrap = !this.table_wrap;
                                                cx.notify();
                                            })),
                                    )
                                })
                        })
                    }),
            ))
    }
}

#[derive(Debug, Clone, Default)]
struct ScrollOutline {
    /// Pairs of (source line, preview list item), including document start/end.
    anchors: Vec<(f32, f32)>,
    /// `anchors` 的转置，反向查表用。滚动时每帧现算会白白分配一个 Vec。
    reverse: Vec<(f32, f32)>,
}

impl ScrollOutline {
    fn new(anchors: Vec<(f32, f32)>) -> Self {
        let reverse = anchors.iter().map(|(line, item)| (*item, *line)).collect();
        Self { anchors, reverse }
    }

    fn item_for_line(&self, line: f32) -> f32 {
        map_axis(line, &self.anchors)
    }

    fn line_for_item(&self, item: f32) -> f32 {
        map_axis(item, &self.reverse)
    }
}

fn map_axis(pos: f32, anchors: &[(f32, f32)]) -> f32 {
    if anchors.is_empty() {
        return 0.0;
    }
    if anchors.len() == 1 || pos <= anchors[0].0 {
        return anchors[0].1;
    }
    for pair in anchors.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if pos <= x1 {
            if (x1 - x0).abs() < f32::EPSILON {
                return y0;
            }
            let t = ((pos - x0) / (x1 - x0)).clamp(0.0, 1.0);
            return y0 + t * (y1 - y0);
        }
    }
    anchors[anchors.len() - 1].1
}

fn is_atx_heading(line: &str) -> bool {
    let t = line.trim();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes) && (t.len() == hashes || t.as_bytes().get(hashes) == Some(&b' '))
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

fn is_list_item(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        return true;
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && t.as_bytes().get(digits..digits + 2) == Some(b". ")
}

fn is_hr(line: &str) -> bool {
    let t: String = line.trim().chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3
        && (t.bytes().all(|b| b == b'-')
            || t.bytes().all(|b| b == b'*')
            || t.bytes().all(|b| b == b'_'))
}

/// Approximate gpui-kit markdown list rows: each ATX heading, fence, rule,
/// list, blockquote or paragraph is one top-level block.
fn markdown_scroll_outline(source: &str) -> ScrollOutline {
    let lines: Vec<&str> = source.split('\n').collect();
    let last_line = lines.len().saturating_sub(1);
    let mut headings: Vec<(usize, usize)> = Vec::new();
    let mut next_item = 0usize;
    let mut in_fence = false;
    let mut para_open = false;
    let mut list_open = false;
    let mut quote_open = false;

    let close_flow = |para: &mut bool, list: &mut bool, quote: &mut bool| {
        *para = false;
        *list = false;
        *quote = false;
    };

    for (line_idx, line) in lines.iter().enumerate() {
        if is_fence(line) {
            if !in_fence {
                close_flow(&mut para_open, &mut list_open, &mut quote_open);
                next_item += 1;
                in_fence = true;
            } else {
                in_fence = false;
            }
            continue;
        }
        if in_fence {
            continue;
        }
        if line.trim().is_empty() {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            continue;
        }
        if is_atx_heading(line) {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            headings.push((line_idx, next_item));
            next_item += 1;
            continue;
        }
        if is_hr(line) {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            next_item += 1;
            continue;
        }
        if line.trim_start().starts_with('>') {
            if !quote_open {
                close_flow(&mut para_open, &mut list_open, &mut quote_open);
                quote_open = true;
                next_item += 1;
            }
            continue;
        }
        if is_list_item(line) {
            if !list_open {
                close_flow(&mut para_open, &mut list_open, &mut quote_open);
                list_open = true;
                next_item += 1;
            }
            continue;
        }
        if !para_open {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            para_open = true;
            next_item += 1;
        }
    }

    let last_item = next_item.saturating_sub(1);
    let mut anchors: Vec<(f32, f32)> = Vec::new();
    if headings.first().is_none_or(|(line, _)| *line > 0) {
        anchors.push((0.0, 0.0));
    }
    for (line, item) in headings {
        let pair = (line as f32, item as f32);
        if anchors.last() != Some(&pair) {
            anchors.push(pair);
        }
    }
    let end = (last_line as f32, last_item as f32);
    if anchors.last() != Some(&end) {
        anchors.push(end);
    }
    ScrollOutline::new(anchors)
}

#[cfg(test)]
mod tests {
    use super::{
        KbMode, apply_preview_task_toggle, build_kb_tree, file_uri_to_path, flatten_kb_tree,
        highlights_for_preview, kb_heading_accent, kb_heading_accents, kb_heading_size,
        markdown_heading_range, markdown_scroll_outline, parse_wiki_href, preview_markdown_in,
        resolve_preview_image_path, wikilinks_for_preview_in,
    };
    use gpui_kit::px;
    use std::path::PathBuf;

    #[test]
    fn flatten_tree_follows_expanded_dirs() {
        let entries = vec![
            ("C:/kb/a.md".to_string(), "a.md".to_string(), None),
            ("C:/kb/dir/b.md".to_string(), "dir/b.md".to_string(), None),
            (
                "C:/kb/dir/deep/c.md".to_string(),
                "dir/deep/c.md".to_string(),
                None,
            ),
        ];
        let nodes = build_kb_tree(&entries);
        // 全收起：只有根级两项（a.md 与 dir）。
        let mut rows = Vec::new();
        flatten_kb_tree(&nodes, 0, false, &Default::default(), &mut rows);
        assert_eq!(
            rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
            vec!["dir", "a.md"]
        );
        assert!(rows.iter().all(|r| r.depth == 0));
        assert!(rows[0].is_dir && !rows[0].open);

        // 展开 dir：b.md 进列表，deep 仍收起。
        let mut expanded = std::collections::HashSet::new();
        expanded.insert("dir".to_string());
        let mut rows = Vec::new();
        flatten_kb_tree(&nodes, 0, false, &expanded, &mut rows);
        assert_eq!(
            rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
            vec!["dir", "dir/deep", "dir/b.md", "a.md"]
        );
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[2].depth, 1);
        assert!(rows[0].open && !rows[1].open);
        assert!(!rows[2].open && !rows[2].is_dir);

        // 筛选时全展开：三层都摊平，深度逐级 +1。
        let mut rows = Vec::new();
        flatten_kb_tree(&nodes, 0, true, &Default::default(), &mut rows);
        assert_eq!(
            rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
            vec!["dir", "dir/deep", "dir/deep/c.md", "dir/b.md", "a.md"]
        );
        assert_eq!(rows[2].depth, 2);
        assert!(rows.iter().filter(|r| r.is_dir).all(|r| r.open));
    }

    #[test]
    fn kb_mode_round_trips_and_cycles() {
        for mode in [KbMode::Live, KbMode::Source, KbMode::Preview] {
            assert_eq!(KbMode::from_pref(mode.as_str()), mode);
        }
        // 历史值缺失或写坏时回到分栏，和旧版本行为一致。
        assert_eq!(KbMode::from_pref(""), KbMode::Live);
        assert_eq!(KbMode::from_pref(" PREVIEW "), KbMode::Preview);
        // `fuse` / `edit` 是已取消的「就地编辑」，当作未知值回落到分栏。
        assert_eq!(KbMode::from_pref("fuse"), KbMode::Live);
        assert_eq!(KbMode::from_pref("edit"), KbMode::Live);
        // Ctrl+E 在三态之间循环，一个都不会被跳过。
        assert_eq!(KbMode::Live.next(), KbMode::Source);
        assert_eq!(KbMode::Source.next(), KbMode::Preview);
        assert_eq!(KbMode::Preview.next(), KbMode::Live);
    }

    #[test]
    fn outline_reverse_lookup_matches_forward() {
        let outline = markdown_scroll_outline(
            "# A
text

## B
more
",
        );
        for line in [0.0f32, 1.0, 2.0] {
            let item = outline.item_for_line(line);
            let back = outline.line_for_item(item);
            // 锚点之间线性插值，映射回去应落在同一行附近。
            assert!(
                (back - line).abs() < 1.5,
                "line {line} -> item {item} -> {back}"
            );
        }
    }

    #[test]
    fn wikilinks_become_preview_links() {
        let md = "见 [[note]] 与 [[other|其它]]。";
        assert_eq!(
            wikilinks_for_preview_in(md, &[]),
            "见 [note](wiki:///note) 与 [其它](wiki:///other)。"
        );
        assert_eq!(
            wikilinks_for_preview_in("[[note#A section]] 与 [[#Here]] 与 [[a b]]", &[]),
            "[note#A section](wiki:///note#A%20section) 与 [#Here](wiki:///#Here) 与 [a b](wiki:///a%20b)"
        );
        assert_eq!(
            parse_wiki_href("wiki:///note#A%20section"),
            Some(("note".into(), Some("A section".into())))
        );
        assert_eq!(
            parse_wiki_href("wiki:///#Here"),
            Some(("".into(), Some("Here".into())))
        );
    }

    #[test]
    fn preview_heading_range_matches_fragment() {
        let md = "# Intro\n\npara\n\n## A section\n";
        let range = markdown_heading_range(md, "A section").unwrap();
        assert_eq!(&md[range.clone()], "## A section");
        assert_eq!(
            markdown_heading_range(md, "a-section").map(|r| &md[r]),
            Some("## A section")
        );
        assert!(markdown_heading_range(md, "missing").is_none());
    }

    #[test]
    fn image_wikilinks_become_markdown_images() {
        assert_eq!(
            wikilinks_for_preview_in("见 ![[photo.png]] 与 [[note]]。", &[]),
            "见 ![photo.png](photo.png) 与 [note](wiki:///note)。"
        );
        assert_eq!(
            wikilinks_for_preview_in("![[assets/a.jpg|图]]", &[]),
            "![图](assets/a.jpg)"
        );
        assert_eq!(
            wikilinks_for_preview_in("![[my photo.png]]", &[]),
            "![my photo.png](<my photo.png>)"
        );
        assert_eq!(
            wikilinks_for_preview_in("见 ![[note]]。", &[]),
            "见 [note](wiki:///note)。"
        );
    }

    #[test]
    fn note_embeds_quote_an_excerpt() {
        let tmp = std::env::temp_dir().join(format!("wb-kb-embed-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("note.md");
        std::fs::write(
            &path,
            "---\ntitle: x\n---\n# Hello\n\nfirst para\n\n- [ ] task\n",
        )
        .unwrap();
        let files = vec![(path.to_string_lossy().into(), "note.md".into())];
        let preview = super::preview_markdown_in("见 ![[note]]", &files);
        assert!(preview.contains("[note](wiki:///note)"));
        assert!(preview.contains("first para"));
        assert!(preview.contains("- task"));
        assert!(!preview.contains("[ ]"));
        assert!(!preview.contains("title: x"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn relative_image_prefers_note_dir() {
        let tmp = std::env::temp_dir().join(format!("wb-kb-img-{}", std::process::id()));
        let note_dir = tmp.join("notes");
        let root = tmp.clone();
        std::fs::create_dir_all(&note_dir).unwrap();
        std::fs::write(note_dir.join("a.png"), b"note").unwrap();
        std::fs::write(root.join("a.png"), b"root").unwrap();
        let path = resolve_preview_image_path("a.png", Some(&note_dir), Some(&root), &[]).unwrap();
        assert_eq!(path, note_dir.join("a.png"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn relative_image_falls_back_to_library_root() {
        let tmp = std::env::temp_dir().join(format!("wb-kb-img-root-{}", std::process::id()));
        let note_dir = tmp.join("notes");
        std::fs::create_dir_all(tmp.join("assets")).unwrap();
        std::fs::create_dir_all(&note_dir).unwrap();
        std::fs::write(tmp.join("assets").join("pic.png"), b"root").unwrap();
        let path =
            resolve_preview_image_path("assets/pic.png", Some(&note_dir), Some(&tmp), &[]).unwrap();
        assert_eq!(path, tmp.join("assets").join("pic.png"));
        let vault = resolve_preview_image_path("/assets/pic.png", Some(&note_dir), Some(&tmp), &[])
            .unwrap();
        assert_eq!(vault, tmp.join("assets").join("pic.png"));
        let parent = tmp.join("assets").join("pic.png");
        let nested = note_dir.join("sub");
        std::fs::create_dir_all(&nested).unwrap();
        let via_parent =
            resolve_preview_image_path("../../assets/pic.png", Some(&nested), Some(&tmp), &[])
                .unwrap();
        assert_eq!(via_parent, parent);
        let listed = resolve_preview_image_path(
            "pic.png",
            Some(&note_dir),
            Some(&tmp),
            &[(
                parent.to_string_lossy().into_owned(),
                "assets/pic.png".into(),
            )],
        )
        .unwrap();
        assert_eq!(listed, parent);
        let spaced = note_dir.join("my photo.png");
        std::fs::write(&spaced, b"sp").unwrap();
        let via_space =
            resolve_preview_image_path("my%20photo.png", Some(&note_dir), Some(&tmp), &[]).unwrap();
        assert_eq!(via_space, spaced);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn file_uri_decodes_windows_path() {
        let path = file_uri_to_path("file:///C:/kb/a%20b.png").unwrap();
        assert_eq!(path, PathBuf::from(r"C:/kb/a b.png"));
    }

    #[test]
    fn nests_files_under_directories() {
        let entries = vec![
            ("/lib/readme.md".into(), "readme.md".into(), None),
            ("/lib/notes/a.md".into(), "notes/a.md".into(), None),
            (
                "/lib/notes/2024/b.md".into(),
                "notes\\2024\\b.md".into(),
                Some("L2 · hello".into()),
            ),
        ];
        let tree = build_kb_tree(&entries);
        assert_eq!(tree.len(), 2);
        assert!(tree[0].file_path.is_none());
        assert_eq!(tree[0].name, "notes");
        assert_eq!(tree[1].name, "readme.md");
        assert_eq!(tree[0].children.len(), 2);
        assert_eq!(tree[0].children[0].name, "2024");
        assert_eq!(tree[0].children[1].name, "a.md");
        assert_eq!(
            tree[0].children[0].children[0].snippet.as_deref(),
            Some("L2 · hello")
        );
    }

    #[test]
    fn live_outline_maps_headings_to_blocks() {
        let md = "# A\n\npara\n\n## B\n";
        let outline = markdown_scroll_outline(md);
        assert!((outline.item_for_line(0.0) - 0.0).abs() < 0.01);
        assert!((outline.item_for_line(4.0) - 2.0).abs() < 0.01);
        let mid = outline.item_for_line(2.0);
        assert!(mid > 0.4 && mid < 1.6);
        assert!((outline.line_for_item(2.0) - 4.0).abs() < 0.01);
    }

    #[test]
    fn heading_accents_follow_theme() {
        let theme = gpui_kit::component::Theme::default();
        let accents = kb_heading_accents(&theme);
        assert_eq!(kb_heading_accent(1, &accents), theme.primary);
        assert_eq!(kb_heading_accent(2, &accents), theme.magenta);
        assert_eq!(kb_heading_accent(3, &accents), theme.yellow);
        assert_eq!(kb_heading_accent(4, &accents), theme.green);
        assert_eq!(kb_heading_accent(5, &accents), theme.cyan);
        assert_eq!(kb_heading_accent(6, &accents), theme.blue);
        // 越界级别收敛到最后一档，不会 panic。
        assert_eq!(kb_heading_accent(9, &accents), theme.blue);
        assert_eq!(kb_heading_size(1, px(16.)), px(32.));
        assert_eq!(kb_heading_size(2, px(16.)), px(25.6));
        assert_eq!(kb_heading_size(3, px(16.)), px(20.8));
        assert_eq!(kb_heading_size(4, px(16.)), px(17.92));
        assert_eq!(kb_heading_size(5, px(16.)), px(16.));
        assert_eq!(kb_heading_size(6, px(16.)), px(14.08));
        let sizes: Vec<_> = (1..=6)
            .map(|level| kb_heading_size(level, px(16.)))
            .collect();
        assert!(sizes.windows(2).all(|pair| pair[0] > pair[1]));
    }

    #[test]
    fn highlights_become_mark_tags() {
        assert_eq!(
            highlights_for_preview("见 ==重点== 即可。"),
            "见 <mark color=\"#ffa000\">重点</mark> 即可。"
        );
        assert_eq!(highlights_for_preview("`==raw==`"), "`==raw==`");
        assert_eq!(
            highlights_for_preview("```\n==code==\n```"),
            "```\n==code==\n```"
        );
        assert_eq!(
            preview_markdown_in("[[n]] 与 ==x==", &[]),
            "[n](wiki:///n) 与 <mark color=\"#ffa000\">x</mark>"
        );
    }

    #[test]
    fn toggling_a_task_maps_through_wikilinks() {
        let source = "见 [[note]]\n- [ ] 待办\n";
        let preview = preview_markdown_in(source, &[]);
        let marker = preview.find("[ ]").map(|i| i..i + 3).unwrap();
        let next = apply_preview_task_toggle(source, &preview, marker, true).unwrap();
        assert_eq!(next, "见 [[note]]\n- [x] 待办\n");
    }
}

#[cfg(test)]
mod bench {
    use super::{ScrollOutline, markdown_scroll_outline, preview_markdown_in};

    /// §5 基线：5000 字笔记的预览转换 + 滚动大纲构建耗时（不依赖窗口）。
    /// 跑法：`cargo test -p wb-app --bin my-workbench -- --ignored --nocapture bench_`
    #[test]
    #[ignore = "性能基线，用 --ignored 手动跑"]
    fn bench_preview_and_outline_5000_chars() {
        let mut body = String::from("# 标题\n\n");
        let mut section = 0;
        while body.chars().count() < 5000 {
            section += 1;
            body.push_str(&format!(
                "## 小节 {section}\n\n一段正文，里面带 `代码`、**强调** 和 [[笔记{}]] 链接。\n\n- 列表项一\n- 列表项二\n\n",
                section % 50
            ));
        }
        let files: Vec<(String, String)> = (0..500)
            .map(|i| (format!("C:/vault/笔记{i}.md"), format!("笔记{i}.md")))
            .collect();

        let started = std::time::Instant::now();
        let preview = preview_markdown_in(&body, &files);
        let preview_cost = started.elapsed();

        let started = std::time::Instant::now();
        let outline = markdown_scroll_outline(&body);
        let outline_cost = started.elapsed();

        println!(
            "bench app/note: chars={} preview={:?} ({} bytes md) outline={:?} ({} items)",
            body.chars().count(),
            preview_cost,
            preview.len(),
            outline_cost,
            outline_items(&outline)
        );
        assert!(!preview.is_empty());
    }

    fn outline_items(outline: &ScrollOutline) -> usize {
        outline.line_for_item(outline.item_for_line(f32::INFINITY)) as usize + 1
    }
}
