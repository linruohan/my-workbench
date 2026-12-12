//! 可选的帧日志，用于实机滚动帧率基线（`scripts/baseline/`）。
//!
//! 设置 `WB_FRAME_LOG=<文件路径>` 后，界面每次 `render` 依次追加一行
//! `"<相对微秒>\t<label>"`。脚本按相邻时间戳差算帧间隔，不需要在应用里埋点
//! 统计逻辑，也不影响未设置环境变量时的运行（只初始化一次，之后是空判断）。
//!
//! 为什么不用 `#[cfg(debug_assertions)]`：release 构建才是真实性能，
//! 帧基线必须能在 release 上采；环境变量是唯一开关。

use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static LOG: OnceLock<Option<Mutex<File>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

fn log() -> Option<&'static Mutex<File>> {
    LOG.get_or_init(|| {
        let path = std::env::var_os("WB_FRAME_LOG")?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
            .ok()?;
        Some(Mutex::new(file))
    })
    .as_ref()
}

/// 记录一帧。未设置 `WB_FRAME_LOG` 时立刻返回。
pub fn frame_tick(label: &'static str) {
    let Some(log) = log() else { return };
    let start = START.get_or_init(Instant::now);
    let us = start.elapsed().as_micros();
    let mut guard = log.lock().unwrap_or_else(|e| e.into_inner());
    // 每帧一行：60fps 也只有 60 次小写，不需要额外缓冲；进程退出时由系统落盘。
    let _ = writeln!(guard, "{us}\t{label}");
}
