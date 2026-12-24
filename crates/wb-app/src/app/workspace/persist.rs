//! `workspaces.json` 读写与选中目录上溯。

use super::*;

/// 读取已保存的工作区列表与活动下标；文件缺失或损坏时返回空列表。
///
/// 这里**不过滤**「目录暂时不可达」的工作区：启动时一次 `is_dir() == false`
/// 就把条目丢掉（再回写文件），移动硬盘、网络盘、OneDrive 没挂载时启动一次，
/// 用户的工作区入口就永久消失了。可达性是 `WorkspaceEntry::offline` 现算的
/// 状态，不影响 `workspaces.json` 的内容。
pub(in crate::app) fn load_workspace_state() -> (Vec<std::path::PathBuf>, usize) {
    let Ok(path) = wb_store::data_file_path(WORKSPACES_FILE) else {
        return (Vec::new(), 0);
    };
    load_workspace_state_at(&path)
}

pub(in crate::app) fn load_workspace_state_at(
    path: &std::path::Path,
) -> (Vec<std::path::PathBuf>, usize) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (Vec::new(), 0);
    };
    match serde_json::from_str::<WorkspacesFile>(&text) {
        Ok(file) => (
            file.roots
                .into_iter()
                .map(std::path::PathBuf::from)
                .collect(),
            file.active,
        ),
        Err(err) => {
            log::warn!("读取工作区配置失败: {err}");
            // 与 `workbench.json` 同一套语义：坏文件留档，下一次保存不覆盖它。
            quarantine_workspaces_file(path);
            (Vec::new(), 0)
        }
    }
}

/// 把损坏的 `workspaces.json` 改名留档（保留最近 5 份）。
pub(in crate::app) fn quarantine_workspaces_file(path: &std::path::Path) {
    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let stamp = wb_domain::format_local_stamp(wb_store::now_ms());
    let mut dest = dir.join(format!("workspaces.corrupt-{stamp}.json"));
    let mut n = 1usize;
    while dest.exists() {
        dest = dir.join(format!("workspaces.corrupt-{stamp}-{n}.json"));
        n += 1;
    }
    if let Err(err) = std::fs::rename(path, &dest) {
        log::warn!("留档损坏的工作区配置失败: {err}");
        return;
    }
    // 只留最近 5 份，旧副本只占磁盘。
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut files: Vec<std::path::PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with("workspaces.corrupt-") && name.ends_with(".json")
                    })
            })
            .collect();
        files.sort();
        while files.len() > 5 {
            let _ = std::fs::remove_file(files.remove(0));
        }
    }
}

fn workspace_write_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub(in crate::app) fn workspace_roots(workspaces: &[WorkspaceEntry]) -> Vec<String> {
    workspaces
        .iter()
        .map(|entry| entry.root.to_string_lossy().to_string())
        .collect()
}

/// 把工作区列表与活动下标写回数据目录。
pub(in crate::app) fn save_workspace_state(workspaces: &[WorkspaceEntry], active: usize) {
    let Ok(path) = wb_store::data_file_path(WORKSPACES_FILE) else {
        return;
    };
    let roots = workspace_roots(workspaces);
    let _guard = workspace_write_lock();
    if let Err(err) = write_workspace_state_at(&path, &roots, active) {
        log::warn!("写入工作区配置失败: {err}");
    }
}

/// 后台写盘：拿到锁后再看代次，丢掉已经被更新切换盖掉的旧结果。
pub(in crate::app) fn save_workspace_state_if_current(
    path: &std::path::Path,
    roots: &[String],
    active: usize,
    watch: &std::sync::atomic::AtomicU64,
    generation: u64,
) {
    let _guard = workspace_write_lock();
    if watch.load(std::sync::atomic::Ordering::SeqCst) != generation {
        return;
    }
    if let Err(err) = write_workspace_state_at(path, roots, active) {
        log::warn!("写入工作区配置失败: {err}");
    }
}

/// 探测仓库根是否可达；可达时顺手把旧 `.wb/` 迁到 `.hadron/`。
pub(in crate::app) fn probe_root_online(root: &std::path::Path) -> bool {
    let online = root.is_dir();
    if online {
        wb_hadron::app::migrate_repo_dir(root);
    }
    online
}

/// 同一秒连点「新会话」时补序号，保证目录名唯一。
pub(in crate::app) fn next_parallel_session_id(
    stamp: &str,
    taken: &dyn Fn(&str) -> bool,
) -> String {
    let mut id = stamp.to_string();
    let mut suffix = 1;
    while taken(&id) {
        id = format!("{stamp}_{suffix}");
        suffix += 1;
    }
    id
}

/// 临时文件 + rename，与 `workbench.json` / `prefs.json` 一致：
/// 写一半掉电也不会留下半截 JSON（那会被当成损坏文件而丢掉整个工作区列表）。
pub(in crate::app) fn write_workspace_state_at(
    path: &std::path::Path,
    roots: &[String],
    active: usize,
) -> std::io::Result<()> {
    let file = WorkspacesFile {
        active,
        roots: roots.to_vec(),
    };
    let text = serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// 目录选择器归一化后的结果。
pub(in crate::app) struct PickedWorkspace {
    /// 仓库根目录（`.hadron/` 的父目录）。
    pub(in crate::app) root: std::path::PathBuf,
    /// 若用户直接选到了某个会话目录，这里是要恢复的会话 id。
    pub(in crate::app) session_id: Option<String>,
}

/// 把用户选中的目录归一成「仓库根 +（可选）会话 id」。
///
/// 规则：路径里出现 `.hadron` 组件就取其前面部分作为仓库根；如果后面紧跟
/// `sessions/<id>`，说明用户点到了某个会话目录，顺便把它作为要打开的会话。
pub(in crate::app) fn resolve_picked_workspace(picked: std::path::PathBuf) -> PickedWorkspace {
    let components: Vec<_> = picked.components().collect();
    let Some(hadron_index) = components.iter().position(|component| {
        // 运行目录统一为 `.hadron`，选到它或它下面的会话目录都上溯到仓库根。
        matches!(component.as_os_str().to_str(), Some(".hadron"))
    }) else {
        return PickedWorkspace {
            root: picked,
            session_id: None,
        };
    };
    let mut root: std::path::PathBuf = components[..hadron_index].iter().collect();
    if root.as_os_str().is_empty() {
        root = picked.clone();
    }
    let rest = &components[hadron_index + 1..];
    let session_id = match rest {
        [sessions, id, ..] if sessions.as_os_str() == "sessions" => {
            Some(id.as_os_str().to_string_lossy().to_string())
        }
        _ => None,
    };
    PickedWorkspace { root, session_id }
}
