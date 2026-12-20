//! 宿主工具：任务、笔记、定时、会话与设置。

use super::super::ToolSpec;

mod notes;
mod schedule;
mod session;
mod settings;
mod tasks;

pub fn builtin_host_tools() -> Vec<ToolSpec> {
    let mut tools = tasks::task_tools();
    tools.extend(notes::note_tools());
    tools.extend(schedule::schedule_tools());
    tools.extend(session::session_tools());
    tools.extend(settings::settings_tools());
    tools
}
