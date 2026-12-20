//! 工作区条目：会话列表、归档与可达性。

use super::*;

impl WorkspaceEntry {
    /// 由目录路径构造条目，并顺带读出会话名与归档会话列表。
    pub(in crate::app) fn new(root: std::path::PathBuf) -> Self {
        let label = root
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| root.to_string_lossy().to_string());
        let offline = !root.is_dir();
        let mut entry = Self {
            root,
            label,
            active_label: String::new(),
            sessions: Vec::new(),
            archived_open: true,
            archived_ids: None,
            offline,
        };
        if entry.offline {
            return entry;
        }
        // 兼容旧版本：旧工作区的 `.wb/` 先改名为 `.hadron/`，再读取会话数据。
        wb_hadron::app::migrate_repo_dir(&entry.root);
        entry.reload_sessions();
        entry
    }

    /// 重新探测目录是否可达；从不可达恢复时补上构造时跳过的迁移与会话读取。
    ///
    /// 只在用户显式点这个工作区时调用，不在渲染里做：网络路径的 `is_dir()`
    /// 可能卡在协议超时上，不能每帧问一次。
    pub(in crate::app) fn refresh_availability(&mut self) -> bool {
        let offline = !self.root.is_dir();
        let changed = offline != self.offline;
        self.offline = offline;
        if changed && !offline {
            wb_hadron::app::migrate_repo_dir(&self.root);
            self.reload_sessions();
        }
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

    /// 重新读取该工作区的会话名与归档会话。
    pub(in crate::app) fn reload_sessions(&mut self) {
        if self.offline {
            return;
        }
        self.sessions = load_workspace_sessions(&self.sessions_dir());
        self.archived_ids = std::fs::read(self.archived_ids_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok());
        self.active_label = wb_hadron::session::read_session_name(&self.field_path())
            .unwrap_or_else(|| "当前会话".to_string());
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

    /// 归档 / 取消归档一个会话，并把左栏列表刷新到最新。
    pub(in crate::app) fn set_session_archived(
        &mut self,
        session_id: &str,
        archived: bool,
    ) -> std::io::Result<()> {
        let mut ids = self.archived_snapshot();
        if archived {
            if !ids.iter().any(|id| id == session_id) {
                ids.push(session_id.to_string());
            }
        } else {
            ids.retain(|id| id != session_id);
        }
        self.save_archived_ids(&ids)?;
        self.archived_ids = Some(ids);
        self.reload_sessions();
        Ok(())
    }

    /// 删除一个已关闭的会话目录，并把它从归档标记里抹掉。
    pub(in crate::app) fn delete_session(&mut self, session_id: &str) {
        // 只删 `sessions/<id>`；拒收路径片段，避免删到会话目录之外。
        if session_id.is_empty()
            || session_id == "active"
            || session_id == "."
            || session_id == ".."
            || session_id.contains(['/', '\\'])
        {
            return;
        }
        let dir = self.sessions_dir().join(session_id);
        if let Err(err) = std::fs::remove_dir_all(&dir) {
            log::warn!("删除会话目录失败 {}: {err}", dir.display());
        }
        if let Some(mut ids) = self.archived_ids.clone() {
            ids.retain(|id| id != session_id);
            if let Err(err) = self.save_archived_ids(&ids) {
                log::warn!("更新归档标记失败: {err}");
            }
            self.archived_ids = Some(ids);
        }
        self.reload_sessions();
    }

    /// 保证活动 field 有会话名（没有就写入 8 位随机名），并刷新显示名。
    pub(in crate::app) fn ensure_active_name(&mut self) {
        if let Some(name) = wb_hadron::session::ensure_session_name(&self.field_path()) {
            self.active_label = name;
        }
    }
}
