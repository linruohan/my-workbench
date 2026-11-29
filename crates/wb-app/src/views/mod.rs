// 旧的 AgentPane / InspectorPane / 旧可视化已由 hadron 聊天区与右栏替代，
// 对应源文件已移除，避免与 wb-hadron 中的实现重复。
pub mod knowledge;
mod model_settings;
pub mod settings;
mod task_form;
pub mod tasks;
pub mod timed;

pub use knowledge::*;
pub use settings::*;
pub use tasks::*;
pub use timed::*;

use gpui_kit::{Context, PathPromptOptions};
use std::path::PathBuf;

/// Pick a folder the way Zed does: `prompt_for_paths` runs the native dialog on
/// another thread. Calling `rfd` inside a click handler pumps the window
/// procedure while `App` is borrowed and aborts on `RefCell already borrowed`.
pub fn prompt_directory<T: 'static>(
    cx: &mut Context<T>,
    apply: impl FnOnce(&mut T, Option<PathBuf>, &mut Context<T>) + 'static,
) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |this, async_cx| {
        let picked = match rx.await {
            Ok(Ok(Some(mut paths))) => paths.pop(),
            Ok(Err(err)) => {
                log::warn!("选择目录失败: {err}");
                None
            }
            _ => None,
        };
        this.update(async_cx, |view, cx| apply(view, picked, cx))
            .ok();
    })
    .detach();
}
