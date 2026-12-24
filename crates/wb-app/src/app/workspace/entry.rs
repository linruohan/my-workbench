//! 工作区条目：会话列表、归档与可达性。

use super::*;

impl WorkspaceEntry {
    /// 只记下路径，不探磁盘。启动时非活动工作区、以及新增工作区先走这里，
    /// 可达性放到后台探测，避免网络路径的 `is_dir()` 卡住界面。
    pub(in crate::app) fn listed(root: std::path::PathBuf) -> Self {
        let label = root
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| root.to_string_lossy().to_string());
        Self {
            root,
            label,
            active_label: String::new(),
            sessions: Vec::new(),
            archived_open: true,
            archived_ids: None,
            sessions_list_gen: 0,
            sessions_loaded: false,
            offline: false,
        }
    }

    /// 写入探测结果。返回可达性是否变化。
    pub(in crate::app) fn apply_online(&mut self, online: bool) -> bool {
        let offline = !online;
        let changed = offline != self.offline;
        self.offline = offline;
        changed
    }

    /// 活动会话的 field 文件路径：`<repo>/.hadron/field.jsonl`。
    pub(in crate::app) fn field_path(&self) -> std::path::PathBuf {
        self.root.join(".hadron").join("field.jsonl")
    }

    /// 归档会话目录：`<repo>/.hadron/sessions/`。
    pub(in crate::app) fn sessions_dir(&self) -> std::path::PathBuf {
        self.root.join(".hadron").join("sessions")
    }

    /// 丢掉尚未落地的后台会话列表，避免乐观更新被旧扫描盖掉。
    pub(in crate::app) fn bump_sessions_list_gen(&mut self) {
        self.sessions_list_gen = self.sessions_list_gen.wrapping_add(1);
    }

    /// 重新读取该工作区的会话名与归档会话。
    pub(in crate::app) fn reload_sessions(&mut self) {
        if self.offline {
            return;
        }
        let snapshot = load_workspace_session_snapshot(
            &self.sessions_dir(),
            &self.archived_ids_path(),
            &self.field_path(),
        );
        self.apply_session_snapshot(snapshot);
        self.sessions_list_gen = self.sessions_list_gen.wrapping_add(1);
        self.sessions_loaded = true;
    }

    /// 把后台读到的会话投影写回左栏。代数已变说明期间有过同步刷新，丢弃这份旧结果。
    pub(in crate::app) fn apply_session_snapshot_if_current(
        &mut self,
        expected_gen: u64,
        snapshot: WorkspaceSessionSnapshot,
    ) -> bool {
        if self.offline || self.sessions_list_gen != expected_gen {
            return false;
        }
        let changed = self.sessions != snapshot.sessions
            || self.archived_ids != snapshot.archived_ids
            || self.active_label != snapshot.active_label;
        if changed {
            self.apply_session_snapshot(snapshot);
            self.sessions_list_gen = self.sessions_list_gen.wrapping_add(1);
        }
        self.sessions_loaded = true;
        changed
    }

    fn apply_session_snapshot(&mut self, snapshot: WorkspaceSessionSnapshot) {
        self.sessions = snapshot.sessions;
        self.archived_ids = snapshot.archived_ids;
        self.active_label = snapshot.active_label;
        self.sessions_loaded = true;
    }

    /// 归档标记文件：`<repo>/.hadron/sessions/archived.json`。
    pub(in crate::app) fn archived_ids_path(&self) -> std::path::PathBuf {
        self.sessions_dir().join("archived.json")
    }

    /// 当前生效的归档 id 集合。
    ///
    /// 标记文件不存在时把「所有未打开的会话」都当作已归档：升级前它们本来就
    /// 是归档状态，这样升级后「更多」菜单里仍显示「取消归档」。
    pub(in crate::app) fn archived_snapshot(&self) -> Vec<String> {
        match &self.archived_ids {
            Some(ids) => ids.clone(),
            None => self.sessions.iter().map(|s| s.id.clone()).collect(),
        }
    }

    /// 写归档标记文件（先写临时文件再 rename，避免半截 JSON）。
    pub(in crate::app) fn save_archived_ids(&self, ids: &[String]) -> std::io::Result<()> {
        let dir = self.sessions_dir();
        std::fs::create_dir_all(&dir)?;
        let path = self.archived_ids_path();
        let tmp = path.with_extension("json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_vec_pretty(ids).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(&tmp, &path)
    }

    /// 按当前内存列表算出归档后的 id 集合，不写盘。
    pub(in crate::app) fn archived_ids_after(
        &self,
        session_id: &str,
        archived: bool,
    ) -> Vec<String> {
        let mut ids = self.archived_snapshot();
        if archived {
            if !ids.iter().any(|id| id == session_id) {
                ids.push(session_id.to_string());
            }
        } else {
            ids.retain(|id| id != session_id);
        }
        ids
    }

    /// 删除路径是否落在 `sessions/<id>` 内。
    pub(in crate::app) fn deletable_session_id(session_id: &str) -> bool {
        !(session_id.is_empty()
            || session_id == "active"
            || session_id == "."
            || session_id == ".."
            || session_id.contains(['/', '\\']))
    }

    /// 保证活动 field 有会话名（没有就写入 8 位随机名），并刷新显示名。
    pub(in crate::app) fn ensure_active_name(&mut self) {
        if let Some(name) = wb_hadron::session::ensure_session_name(&self.field_path()) {
            self.active_label = name;
        }
    }
}
