use crate::state::AppState;
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle};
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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wb_domain::{
    FindFlags, WikilinkIndex, body_links_to_indexed, extract_wikilinks, find_spans,
    format_local_stamp, is_image_extension, resolve_wikilink, split_wikilink_target,
};
use wb_host::{
    KbFileStamp, create_markdown, list_files_recursive_capped, read_text,
    search_kb_content_cancellable, search_kb_indexed_cancellable, write_text,
};
use wb_store::now_ms;

mod body;
mod files;
mod find;
mod find_bar;
mod outline;
mod pane;
mod preview;
mod preview_scroll;
mod preview_sync;
mod render;
mod sidebar;
mod status_bar;
mod tree;
mod tree_pane;
mod tree_row;

use outline::*;
use preview::*;
use tree::*;
use tree_pane::*;
use tree_row::*;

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
    /// 正在后台组装的文件树签名。同一签名不重复排队。
    tree_pending_sig: String,
    /// 文件树组装代次。列目录或新筛选会丢掉过期结果。
    tree_build_gen: u64,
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
    /// 最近一次后台转换好的预览 Markdown。切模式、勾选任务和标题定位复用它，
    /// 避免再在界面线程读嵌入笔记。
    preview_markdown: String,
    /// 切到预览后要把滚动对到光标所在位置，等预览排版完成再做。
    align_to_cursor: bool,
    /// 已有一个自动保存任务在等。
    save_pending: bool,
    /// 保存代次。同步落盘会加一，过期的后台写入看到代次变了就放弃。
    save_gen: Arc<std::sync::atomic::AtomicU64>,
    /// 同一篇笔记的同步落盘与后台自动保存互斥，避免旧内容盖掉刚写下的新内容。
    save_lock: Arc<Mutex<()>>,
    /// 正在后台读取的笔记路径。读完之前左栏点同一篇不会再开一次。
    opening_path: Option<String>,
    /// 打开代次。连点多篇时只把最新一次读盘结果填进编辑器。
    open_gen: u64,
    /// 后台读完、等下一帧拿到 Window 再写入编辑器。
    pending_open: Option<PendingOpen>,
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

struct PendingOpen {
    generation: u64,
    path: String,
    heading: Option<String>,
    result: Result<String, String>,
}

struct KbTreeNode {
    pub(super) name: String,
    /// Slash-separated path from the library root.
    pub(super) key: String,
    pub(super) file_path: Option<String>,
    pub(super) snippet: Option<String>,
    pub(super) children: Vec<KbTreeNode>,
}

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
