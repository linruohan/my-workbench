// release 构建以 Windows GUI 子系统启动，避免弹出黑色控制台窗口；
// debug 构建保留控制台，方便开发时直接看日志。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod appearance;
mod cli_shim;
mod command_palette;
mod frame_trace;
mod rename_dialog;
mod session_tabs;
mod state;
mod style;
mod themes;
mod timed_deliver;
mod title_bar;
mod tray;
mod views;

// `Assets` only embeds gpui-kit's default icon subset; the app also paints
// icons outside it (Wrench, GitBranch, X), which log "could not find asset".
use gpui_kit::assets::AllAssets;
use gpui_kit::component::TitleBar;
use gpui_kit::*;

/// 日志目录：`<数据目录>/logs`，默认即 `%APPDATA%\my-workbench\logs`。
fn log_dir() -> Option<std::path::PathBuf> {
    Some(wb_store::ensure_data_dir().ok()?.join("logs"))
}

/// 初始化日志。
///
/// release 没有控制台，日志写入 `<数据目录>/logs/workbench.log`；debug 保持输出
/// 到控制台。无论哪种构建，都会设置 `WB_LOG_DIR`，让 wb-gluon 子进程把日志
/// 重定向到同一个目录。
fn init_logging() {
    let dir = log_dir();
    if let Some(dir) = &dir {
        let _ = std::fs::create_dir_all(dir);
        // SAFETY: 此时还在 main 最早期、其他线程尚未启动，不存在并发读写环境变量。
        unsafe { std::env::set_var("WB_LOG_DIR", dir) };
    }
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    #[cfg(not(debug_assertions))]
    if let Some(dir) = &dir {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("workbench.log"));
        if let Ok(file) = file {
            builder.target(env_logger::Target::Pipe(Box::new(file)));
        }
    }
    builder.init();
}

/// 命名互斥体实现的单实例锁。句柄故意泄漏：进程结束由系统回收。
/// 取不到句柄时返回 `true`（宁可多开一次，也不要因为系统问题打不开应用）。
#[cfg(windows)]
fn acquire_single_instance() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "Local\\my-workbench-single-instance\0"
        .encode_utf16()
        .collect();
    // SAFETY: 名字是静态转来的、以 NUL 结尾的宽字符串，指针在调用期间有效。
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if handle.is_null() {
            return true;
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

#[cfg(windows)]
fn show_already_running_notice() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    let text: Vec<u16> = "my-workbench 已经在运行。\n\n为避免两个实例互相覆盖本地数据，本次启动已退出。\n如果看不到窗口，请在系统托盘里找一下。\0"
        .encode_utf16()
        .collect();
    let caption: Vec<u16> = "my-workbench\0".encode_utf16().collect();
    // SAFETY: 正文与标题都是以 NUL 结尾的宽字符串，调用期间均有效。
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

fn main() {
    init_logging();
    cli_shim::install();

    // 两个实例会各自持有一份内存快照并互相覆盖 `workbench.json`，直接堵住。
    #[cfg(windows)]
    if !acquire_single_instance() {
        log::warn!("已有实例在运行，本次启动退出");
        show_already_running_notice();
        return;
    }

    let app = gpui_kit::application().with_assets(AllAssets);
    app.run(move |cx| {
        gpui_kit::init(cx);
        themes::init(cx);
        // TextView remote images (`![…](https://…)`) stay blank without a client.
        match reqwest_client::ReqwestClient::user_agent("my-workbench") {
            Ok(client) => cx.set_http_client(std::sync::Arc::new(client)),
            Err(err) => log::warn!("无法创建图片 HTTP 客户端: {err}"),
        }

        let restore = wb_store::load_prefs()
            .ok()
            .map(|prefs| prefs.general.window_restore)
            .unwrap_or_else(|| "default".into());
        let default_size = size(px(1280.), px(800.));
        let window_bounds = if restore == "maximized" {
            WindowBounds::Maximized(Bounds::centered(None, default_size, cx))
        } else {
            WindowBounds::centered(None, default_size, cx)
        };
        let window_options = WindowOptions {
            window_bounds: Some(window_bounds),
            window_min_size: Some(size(px(960.), px(640.))),
            #[cfg(target_os = "linux")]
            window_background: WindowBackgroundAppearance::Opaque,
            #[cfg(target_os = "linux")]
            window_decorations: Some(WindowDecorations::Client),
            ..TitleBar::window_options()
        };

        gpui_kit::open_window(window_options, cx, |window, cx| {
            cx.new(|cx| app::WorkbenchApp::new(window, cx))
        })
        .expect("无法打开窗口");
    });
}
