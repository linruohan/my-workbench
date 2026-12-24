use crate::command_palette::CommandPalette;
use crate::state::{AppNav, AppState};
use crate::style;
use crate::themes;
use crate::title_bar::workbench_title_bar;
use crate::tray::{self, TrayAction};
use crate::views::{KnowledgePane, SettingsPane, TasksPane, TimedPane};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnimationExt as _, *};
use std::sync::Arc;
use std::time::Duration;
use wb_domain::{
    INBOX_PROJECT_ID, NotificationStatus, RIGHT_SIDEBAR_WIDTH_MAX, RIGHT_SIDEBAR_WIDTH_MIN,
    SIDEBAR_WIDTH_MAX, SIDEBAR_WIDTH_MIN, clamp_right_sidebar_width, clamp_sidebar_width,
    format_local_day, is_today_member,
};
use wb_hadron::app::{WorkbenchNavGroup, WorkbenchNavIcon, WorkbenchNavItem};
use wb_store::now_ms;

actions!(
    workbench,
    [OpenPalette, FocusCapture, Escape, EditLastMessage]
);

mod chamber;
mod empty;
mod lifecycle;
mod nav;
mod nav_ui;
mod notifications;
mod overlays;
mod render;
mod sessions;
mod settings_shell;
mod tick;
mod workspace;

use workspace::{
    OpenSession, PendingSessionReady, WorkspaceEntry, load_workspace_state, probe_root_online,
};

/// 导航缓存的键：仓库修订号 + 今天日期。
struct NavCache {
    revision: u64,
    today: String,
    today_count: usize,
    inbox_count: usize,
    projects: Vec<(String, String)>,
}

/// 没有工作区时给 chamber 用的「空壳」根目录。
///
/// 左栏与浮层都需要一个 chamber 实例来绘制，但此时不该在用户目录里落下
/// `.hadron/`，所以把壳放在数据目录下的 `shell/`，同时也不为它启动守护进程。
pub(super) fn empty_shell_root() -> std::path::PathBuf {
    wb_store::ensure_data_dir()
        .map(|dir| dir.join("shell"))
        .unwrap_or_else(|_| std::env::temp_dir().join("my-workbench-shell"))
}

pub(in crate::app) use chamber::configure_chamber;

pub struct WorkbenchApp {
    state: AppState,
    collapsed: bool,
    right_collapsed: bool,
    ptt_held: bool,
    sidebar_panels: Entity<ResizableState>,
    tasks: Entity<TasksPane>,
    timed: Entity<TimedPane>,
    knowledge: Entity<KnowledgePane>,
    /// 工作区壳 Chamber：左栏、导航注入、设置浮层。
    /// 默认会话打开后与该会话 Chamber 是同一实例，避免同一 field 投影两份。
    chamber: Entity<wb_hadron::app::Chamber>,
    /// 工作区级守护进程句柄。会话池接管后恒为 None，退出时按 field 停进程。
    _gluon: Option<std::process::Child>,
    settings: Entity<SettingsPane>,
    palette: Entity<CommandPalette>,
    /// Sidebar counts and project names for the current repo revision and day.
    nav_cache: Option<NavCache>,
    /// 左栏「工作区」列表：每个目录即一个 hadron workspace。
    workspaces: Vec<WorkspaceEntry>,
    /// 当前活动工作区在 `workspaces` 中的下标。
    active_workspace: usize,
    /// 已打开的会话池：可同时打开多个，各聊各的（每个会话独立 chamber）。
    open_sessions: Vec<OpenSession>,
    /// 前台会话在 `open_sessions` 中的下标。
    active_session: Option<usize>,
    /// 会话池 LRU 计数：每次打开 / 切到前台加一。
    session_use_seq: u64,
    /// 目录选择器回调拿不到 window，先存下来，等渲染时再延后一帧激活。
    pending_workspace_root: Option<std::path::PathBuf>,
    /// 当前打开的重命名弹窗（同一时间只允许一个）。
    rename: Option<Entity<crate::rename_dialog::RenameDialog>>,
    /// 已排队一次 prefs 落盘（拖拽侧栏时每像素写一次盘纯属浪费）。
    prefs_save_pending: bool,
    /// 通知面板的类型筛选（None = 全部）。
    notification_filter: Option<wb_domain::NotificationKind>,
    /// 通知面板用到的行（按 `data_revision` 失效）。面板开着时每帧都要读，
    /// 之前每帧从仓库整份克隆（最多 500 条）。
    notification_rows_rev: u64,
    notification_rows: Vec<wb_domain::AppNotification>,
    /// Kept alive so the OS tray icon is not dropped.
    _tray: Option<tray_icon::TrayIcon>,
    /// 设置开关触发的配置重载代次。连开连关时丢掉过期的后台结果。
    chamber_config_gen: u64,
    /// 打开未入池会话的代次。连点多个会话时只落地最新一次投影。
    session_open_gen: u64,
    /// 后台投影完成、等下一帧拿到 Window 再创建 Chamber。
    pending_session: Option<PendingSessionReady>,
    /// 切工作区时先投影默认会话；若还要恢复指定会话，等壳就绪后再打开。
    pending_workspace_resume: Option<String>,
    /// `workspaces.json` 后台写盘代次。连切工作区时丢掉过期写入。
    workspace_save_gen: Arc<std::sync::atomic::AtomicU64>,
    /// 已占住、尚未出现在会话列表里的并行会话 id。
    reserved_session_ids: Vec<(usize, String)>,
    /// 切工作区可达性探测代次。连点多个工作区时只落地最新一次。
    workspace_activate_gen: u64,
    /// 跨工作区点「新会话」时，等目标工作区探测完成后再建会话。
    pending_new_session_after_activate: bool,
}

impl WorkbenchApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = AppState::load();
        let collapsed = state.with(|s| s.prefs.sidebar_collapsed);
        let right_collapsed = state.with(|s| s.prefs.right_sidebar_collapsed);
        themes::apply_saved_appearance(Some(window), cx);

        let tasks = cx.new(|cx| TasksPane::new(state.clone(), window, cx));
        let timed = cx.new(|cx| TimedPane::new(state.clone(), window, cx));
        let knowledge = cx.new(|cx| KnowledgePane::new(state.clone(), window, cx));
        let settings = cx.new(|cx| SettingsPane::new(state.clone(), window, cx));

        // 左栏「工作区」：一个目录即 hadron 的一个 workspace，配置持久化到
        // `<data>/workspaces.json`；首次启动保持空列表，由主区空态引导用户选择目录。
        let (saved_roots, saved_active) = load_workspace_state();
        let mut workspaces: Vec<WorkspaceEntry> = saved_roots
            .into_iter()
            .map(WorkspaceEntry::listed)
            .collect();
        // 上次活动的工作区可能此刻不可达（移动硬盘 / 网络盘没挂上）：
        // 条目保留，但先切到一个可达的；都不在就留给空态。这里不回写文件。
        // 启动只同步探测活动工作区；其余工作区的 `is_dir` 放到后台，避免网络路径堵住首帧。
        let active_workspace = if workspaces.is_empty() {
            0
        } else {
            let saved = saved_active.min(workspaces.len() - 1);
            let saved_online = probe_root_online(&workspaces[saved].root);
            workspaces[saved].apply_online(saved_online);
            if saved_online {
                saved
            } else {
                for (index, entry) in workspaces.iter_mut().enumerate() {
                    if index == saved {
                        continue;
                    }
                    entry.apply_online(probe_root_online(&entry.root));
                }
                workspaces
                    .iter()
                    .position(|entry| !entry.offline)
                    .unwrap_or(saved)
            }
        };
        // 活动工作区：保证会话有默认名（8 位随机串），再刷新左栏显示。
        if let Some(entry) = workspaces.get_mut(active_workspace)
            && !entry.offline
        {
            entry.ensure_active_name();
            entry.reload_sessions();
        }

        // 没有工作区时也需要一个 chamber 来渲染左栏与浮层：给它一个数据目录下的壳，
        // 不启动守护进程，主区改为「新建工作区」空态。
        let repo_root = workspaces
            .get(active_workspace)
            .filter(|entry| !entry.offline)
            .map(|entry| entry.root.clone())
            .unwrap_or_else(empty_shell_root);
        let has_workspace = workspaces.iter().any(|entry| !entry.offline);

        // Hadron 聊天区 + 右侧栏：初始化字体/快捷键。
        // 启动时只建空壳；有工作区时默认会话由后面的 open_session 投影一次，
        // 再收成左栏/设置用的壳，避免同一 field 准备两遍。
        wb_hadron::config::set_host_owns_theme(true);
        wb_hadron::app::init_embedded(cx, &repo_root);
        wb_hadron::app::bind_embedded_keys(cx);
        let chamber_init = wb_hadron::app::prepare_embedded(&empty_shell_root());
        let chamber = cx.new(|cx| wb_hadron::app::Chamber::embedded(chamber_init, window, cx));
        // 守护进程随默认会话在 open_session 里后台拉起，启动路径不再同步探测。
        let gluon = None;

        // 设置页签与左侧栏点击回调统一注入；切换工作区重建 chamber 时会复用。
        configure_chamber(&chamber, &settings, window, cx);
        // 启动路径不写回 `workspaces.json`：之前为了记住首次添加的目录而每次启动
        // 都重写一份，一旦加载时过滤掉了不可达目录，就把它们永久留掉了。
        // 现在只在用户显式增删/切换工作区时落盘。
        // 首次启动（空工作区）直接把主区切到会话页，让「新建工作区」引导可见。
        if !has_workspace {
            state.with_mut(|s| s.nav = AppNav::Session);
        }

        let host = cx.weak_entity();
        let tasks_for_palette = tasks.downgrade();
        let palette = cx.new(|cx| {
            CommandPalette::new(state.clone(), host.clone(), tasks_for_palette, window, cx)
        });
        let sidebar_panels = cx.new(|_| ResizableState::default());

        let voice_on = state.with(|s| s.prefs.voice.enabled || s.prefs.voice.caps_lock_ptt);
        wb_host::voice_ptt_set_enabled(voice_on);

        cx.bind_keys([
            KeyBinding::new("ctrl-p", OpenPalette, None),
            KeyBinding::new("ctrl-k", OpenPalette, None),
            KeyBinding::new("ctrl-n", FocusCapture, None),
            KeyBinding::new("alt-up", EditLastMessage, None),
            KeyBinding::new("escape", Escape, None),
        ]);

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                this.update(cx, |this, cx| {
                    this.on_tick(cx);
                })
                .ok();
            }
        })
        .detach();

        // PTT 录音态与转写结果需要更密的轮询。语音关闭时放慢，避免空转唤醒 UI。
        cx.spawn(async move |this, cx| {
            loop {
                let fast = this
                    .update(cx, |this, _cx| {
                        this.ptt_held
                            || this
                                .state
                                .with(|s| s.prefs.voice.enabled || s.prefs.voice.caps_lock_ptt)
                    })
                    .unwrap_or(false);
                let wait = if fast { 50 } else { 1_000 };
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                this.update(cx, |this, cx| {
                    this.on_ptt_poll(cx);
                })
                .ok();
            }
        })
        .detach();

        cx.observe_window_appearance(window, |this, window, cx| {
            if matches!(this.state.theme_mode(), wb_domain::ThemeModePref::System) {
                Theme::sync_system_appearance(Some(window), cx);
                themes::reapply_overrides(&this.state, cx);
                cx.notify();
            }
        })
        .detach();

        let tray_on = state.with(|s| s.prefs.tray_enabled);
        let close_to_tray = state.with(|s| s.prefs.close_to_tray);
        let tray_icon = if tray_on { tray::create_tray() } else { None };
        let app = cx.weak_entity();
        let hide_on_close = tray_on && close_to_tray;
        // Close always flushes. With the tray, close hides the window instead of quitting.
        window.on_window_should_close(cx, move |window, cx| {
            if hide_on_close && !tray::is_force_quit() {
                let _ = app.update(cx, |this, cx| this.flush_persistent_state(cx));
                tray::hide_main_window(window);
                return false;
            }
            let _ = app.update(cx, |this, cx| {
                this.flush_persistent_state(cx);
                // 真正退出（非隐藏到托盘）时，一并停止本应用的守护进程。
                this.stop_gluon_daemons();
            });
            true
        });

        // 只有真的建出了托盘才需要轮询托盘事件；否则这个循环会永久空转唤醒 UI 线程。
        if tray_icon.is_some() {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                    let Some(action) = tray::poll_action() else {
                        continue;
                    };
                    this.update(cx, |this, cx| {
                        this.handle_tray_action(action, cx);
                    })
                    .ok();
                }
            })
            .detach();
        }

        let mut app = Self {
            state,
            collapsed,
            right_collapsed,
            ptt_held: false,
            sidebar_panels,
            tasks,
            timed,
            knowledge,
            chamber,
            _gluon: gluon,
            settings,
            palette,
            nav_cache: None,
            workspaces,
            active_workspace,
            open_sessions: Vec::new(),
            active_session: None,
            session_use_seq: 0,
            pending_workspace_root: None,
            rename: None,
            prefs_save_pending: false,
            notification_filter: None,
            notification_rows_rev: u64::MAX,
            notification_rows: Vec::new(),
            _tray: tray_icon,
            chamber_config_gen: 0,
            session_open_gen: 0,
            pending_session: None,
            pending_workspace_resume: None,
            workspace_save_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            reserved_session_ids: Vec::new(),
            workspace_activate_gen: 0,
            pending_new_session_after_activate: false,
        };
        // 有工作区时把默认会话打开在前台；启动阶段不切页，保留用户上次所在页面。
        // open_session 会把默认会话 Chamber 收成工作区壳。
        if has_workspace && !app.workspaces[active_workspace].offline {
            app.open_session(active_workspace, "active", false, window, cx);
        }
        app.sync_hadron_workspace_root();
        let sessions = app.palette_sessions();
        app.palette.update(cx, |palette, cx| {
            palette.refresh_catalog(sessions, cx);
        });
        // 非活动工作区的可达性与会话列表留给后台，不挡首帧。
        app.probe_inactive_workspaces_in_background(cx);
        app.refresh_workspace_sessions_in_background(cx);
        app
    }
}
