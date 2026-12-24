//! Hadron 工作区、会话目录与 `workspaces.json`。

use gpui_kit::Entity;

/// 左栏「工作区」里的一个归档会话。
#[derive(Clone, PartialEq, Eq)]
pub(super) struct WorkspaceSession {
    pub(super) id: String,
    pub(super) label: String,
}

/// 一次从磁盘读出的左栏会话投影。tick 在后台装填，界面只负责替换。
#[derive(Clone, PartialEq, Eq)]
pub(super) struct WorkspaceSessionSnapshot {
    pub(super) sessions: Vec<WorkspaceSession>,
    pub(super) archived_ids: Option<Vec<String>>,
    pub(super) active_label: String,
}

/// 读取工作区的归档会话目录，返回「新 → 旧」排列的会话列表。
pub(super) fn load_workspace_sessions(sessions_dir: &std::path::Path) -> Vec<WorkspaceSession> {
    let mut sessions: Vec<WorkspaceSession> = wb_hadron::model::list_sessions(sessions_dir)
        .into_iter()
        .rev()
        .map(|session| {
            let label = session.name.unwrap_or_else(|| session.id.clone());
            WorkspaceSession {
                id: session.id,
                label,
            }
        })
        .collect();
    sessions.sort_by(|a, b| b.id.cmp(&a.id));
    sessions
}

/// 读取左栏需要的会话名、归档标记和默认会话显示名。
pub(super) fn load_workspace_session_snapshot(
    sessions_dir: &std::path::Path,
    archived_ids_path: &std::path::Path,
    field_path: &std::path::Path,
) -> WorkspaceSessionSnapshot {
    WorkspaceSessionSnapshot {
        sessions: load_workspace_sessions(sessions_dir),
        archived_ids: std::fs::read(archived_ids_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok()),
        active_label: wb_hadron::session::read_session_name(field_path)
            .unwrap_or_else(|| "当前会话".to_string()),
    }
}

/// 会话行「更多」菜单：重命名；已打开的并行会话可关闭（只卸会话池）；
/// 未归档的加「归档」，已归档的加「取消归档」；再「删除」。
/// 工作区默认会话（`active`）不关闭、不归档也不删除，只给重命名。
pub(super) fn session_menu(
    index: usize,
    session_id: &str,
    archived: bool,
    open: bool,
) -> Vec<(String, String)> {
    let mut items = vec![(
        format!("rename-session:{index}:{session_id}"),
        "重命名".to_string(),
    )];
    if session_id != "active" {
        if open {
            items.push((
                format!("close-session:{index}:{session_id}"),
                "关闭".to_string(),
            ));
        }
        items.push(if archived {
            (
                format!("unarchive-session:{index}:{session_id}"),
                "取消归档".to_string(),
            )
        } else {
            (
                format!("archive-session:{index}:{session_id}"),
                "归档".to_string(),
            )
        });
        items.push((
            format!("delete-session:{index}:{session_id}"),
            "删除".to_string(),
        ));
    }
    items
}

/// 左栏「工作区」里的一个工作区：一个目录即 hadron 的一个 workspace。
#[derive(Clone)]
pub(super) struct WorkspaceEntry {
    /// 仓库根目录（`.hadron/` 就落在它下面）。
    pub(super) root: std::path::PathBuf,
    /// 左栏显示的名字，默认取目录名。
    pub(super) label: String,
    /// 当前活动会话的显示名（field 里的 `SessionName`，没有则为「当前会话」）。
    pub(super) active_label: String,
    /// 该工作区的归档会话（新 → 旧）。
    pub(super) sessions: Vec<WorkspaceSession>,
    /// 是否在会话列表里平铺显示归档会话；默认显示，与其他会话排成一样的行。
    /// 组头的归档按钮可切换隐藏/显示。
    pub(super) archived_open: bool,
    /// 显式归档标记（`sessions/archived.json`）。`None` 表示旧工作区：
    /// 文件还不存在，未打开的会话一律视为已归档。
    pub(super) archived_ids: Option<Vec<String>>,
    /// 会话列表代数。同步刷新会加一；后台 tick 只在代数没变时落地。
    pub(super) sessions_list_gen: u64,
    /// 是否已经读过该工作区的会话目录。启动后台补齐或切过去同步读过之后为真。
    pub(super) sessions_loaded: bool,
    /// 目录当前不可达（移动硬盘 / 网络盘没挂上、被临时改名）。
    ///
    /// 可达性只是「现在能不能打开」，不是配置的一部分：不可达时照样保留条目、
    /// 灰显并拒绝激活，绝不能从 `workspaces.json` 里删掉。
    pub(super) offline: bool,
}

mod entry;
/// 一个已打开的会话：独立 field + 独立守护进程的 chamber。
///
/// 并行多会话的关键就在这里：每个会话对应 `<repo>/.hadron/sessions/<id>/`
/// （或工作区默认的 `<repo>/.hadron/`），彼此不共享 field，因此可以各聊各的。
/// 会话池同时打开的会话上限：每个会话一份 chamber 投影、一份 lattice 事件缓存
/// 和（可能）一个 wb-gluon 守护进程，不设上限时内存与进程数随打开数线性增长。
pub(super) const MAX_OPEN_SESSIONS: usize = 6;

pub(super) struct OpenSession {
    /// 所属工作区在 `workspaces` 里的下标。
    pub(super) workspace: usize,
    /// 会话 id；`active` 表示工作区默认会话。
    pub(super) session_id: String,
    /// 左栏显示的名字。
    pub(super) label: String,
    /// 该会话的 field 路径；退出或从会话池卸下时据此停止对应守护进程。
    pub(super) field_path: std::path::PathBuf,
    /// 该会话自己的聊天区实例。
    pub(super) chamber: Entity<wb_hadron::app::Chamber>,
    /// 最近一次被激活 / 打开的序号，会话池满时据此淘汰最久未用（LRU）。
    pub(super) last_used: u64,
    /// 本进程为该会话拉起的守护进程句柄（已有守护进程时为 None）。
    pub(super) _gluon: Option<std::process::Child>,
}

impl OpenSession {
    /// 这个会话是否属于指定工作区。
    pub(super) fn belongs_to(&self, workspace: usize) -> bool {
        self.workspace == workspace
    }
}

/// 后台读完 field 后，等渲染帧创建 Chamber。
pub(super) struct PendingSessionReady {
    pub(super) generation: u64,
    pub(super) workspace: usize,
    pub(super) session_id: String,
    pub(super) focus: bool,
    pub(super) label: String,
    pub(super) field: std::path::PathBuf,
    pub(super) init: wb_hadron::app::EmbeddedChamberInit,
}

/// 会话的 field 路径：`active` 用工作区默认 field，其余用归档目录下的会话 field。
pub(super) fn session_field_path(entry: &WorkspaceEntry, session_id: &str) -> std::path::PathBuf {
    if session_id == "active" {
        entry.field_path()
    } else {
        entry.sessions_dir().join(session_id).join("field.jsonl")
    }
}

/// `workspaces.json` 的落盘结构。
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct WorkspacesFile {
    /// 上次激活的工作区下标。
    #[serde(default)]
    pub(super) active: usize,
    /// 工作区根目录（字符串形式，方便手改）。
    #[serde(default)]
    pub(super) roots: Vec<String>,
}

/// 工作区配置文件名，落在 `wb_store` 的数据目录里。
pub(super) const WORKSPACES_FILE: &str = "workspaces.json";

mod persist;

pub(in crate::app) use persist::*;

#[cfg(test)]
mod tests;
