//! 对端快照导出、合并与启动时 peer 文件处理。

use super::*;

/// 用户放进数据目录、等着被合并的「另一台机器的快照」。
pub const PEER_FILE: &str = "workbench.peer.json";
pub(in crate::persist) const PEER_APPLIED_PREFIX: &str = "peer-applied-";
pub(in crate::persist) const PEER_CONFLICT_PREFIX: &str = "workbench.peer-conflict-";
pub(in crate::persist) const PEER_BAD_PREFIX: &str = "workbench.peer-bad-";

/// 把当前快照写成一份完整快照文件（给网盘 / 另一台机器用）。这不是备份包：
/// 对方拿到后走「合并」而不是整份覆盖。
pub fn export_snapshot_to(dest: &Path, snap: &WorkbenchSnapshot) -> Result<usize> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建目录失败: {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(snap).context("序列化快照失败")?;
    write_text_atomic(dest, &json).with_context(|| format!("写入 {} 失败", dest.display()))?;
    Ok(json.len())
}

/// 从文件读一份快照并**合并**进 `repo`（不是覆盖），合并结果立刻落盘。
/// 冲突时把外部那份另存一份，方便用户自己比对。
pub fn merge_snapshot_from_file(
    repo: &mut MemoryWorkbenchRepository,
    path: &Path,
) -> Result<(crate::sync::MergeReport, Option<PathBuf>)> {
    let remote = read_snapshot_file(path)?;
    let report = merge_remote_snapshot(repo, remote.clone());
    let serial = repo.agent_messages_serial();
    let store = store_path()?;
    let dir = store.parent().unwrap_or_else(|| Path::new("."));
    save_snapshot_into(dir, repo.export_snapshot(), serial)?;
    repo.clear_dirty();
    repo.clear_message_dirty();
    let conflict = if report.conflicts.is_empty() {
        None
    } else {
        write_peer_conflict_copy(&remote)
    };
    Ok((report, conflict))
}

/// 读入对端快照文件。界面路径在后台读盘，避免卡住设置页。
pub fn read_snapshot_file(path: &Path) -> Result<WorkbenchSnapshot> {
    let text = fs::read_to_string(path).with_context(|| format!("读取 {} 失败", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("{} 不是有效的工作台快照", path.display()))
}

/// 把对端快照合并进内存仓库，不落盘。调用方随后自行保存。
pub fn merge_remote_snapshot(
    repo: &mut MemoryWorkbenchRepository,
    remote: WorkbenchSnapshot,
) -> crate::sync::MergeReport {
    let mut local = repo.export_snapshot();
    let report = crate::sync::merge_snapshot(&mut local, remote);
    repo.import_snapshot(local);
    repo.mark_dirty();
    repo.mark_agent_messages_dirty();
    report
}

/// 冲突时把外部那份另存一份，方便用户自己比对。
pub fn write_peer_conflict_copy(remote: &WorkbenchSnapshot) -> Option<PathBuf> {
    let store = store_path().ok()?;
    let dir = store.parent().unwrap_or_else(|| Path::new("."));
    let dest = dir.join(format!(
        "{PEER_CONFLICT_PREFIX}{}.json",
        wb_domain::format_local_stamp(crate::now_ms())
    ));
    let json = serde_json::to_string_pretty(remote).ok()?;
    write_text_atomic(&dest, &json).ok()?;
    Some(dest)
}

/// 启动路径：数据目录里有 `workbench.peer.json` 就先合并，再把它改名成
/// `peer-applied-<stamp>.json`（留档、避免下次重复合并）。
pub(in crate::persist) fn apply_peer_file_on_load(
    repo: &mut MemoryWorkbenchRepository,
    dir: &Path,
) -> Option<String> {
    let peer = dir.join(PEER_FILE);
    if !peer.is_file() {
        return None;
    }
    let stamp = wb_domain::format_local_stamp(crate::now_ms());
    let text = match fs::read_to_string(&peer) {
        Ok(text) => text,
        Err(e) => {
            let dest = dir.join(format!("{PEER_BAD_PREFIX}{stamp}.json"));
            let moved = fs::rename(&peer, &dest).is_ok();
            return Some(format!(
                "另一台机器的快照读不出来（{e}）{}，本次未合并。",
                if moved {
                    format!("，已改名为 {}", dest.display())
                } else {
                    String::new()
                }
            ));
        }
    };
    let remote: WorkbenchSnapshot = match serde_json::from_str(&text) {
        Ok(snap) => snap,
        Err(e) => {
            let dest = dir.join(format!("{PEER_BAD_PREFIX}{stamp}.json"));
            let moved = fs::rename(&peer, &dest).is_ok();
            return Some(format!(
                "{PEER_FILE} 不是有效的工作台快照（{e}）{}，本次未合并。",
                if moved {
                    format!("，已改名为 {}", dest.display())
                } else {
                    String::new()
                }
            ));
        }
    };

    let mut local = repo.export_snapshot();
    let report = crate::sync::merge_snapshot(&mut local, remote.clone());
    repo.import_snapshot(local);
    repo.mark_agent_messages_dirty();
    let serial = repo.agent_messages_serial();
    let save_err = save_snapshot_into(dir, repo.export_snapshot(), serial).err();
    repo.clear_dirty();
    repo.clear_message_dirty();

    let mut line = format!(
        "已合并 {PEER_FILE}：新增 {} / 更新 {} / 本机删除 {} / 冲突 {}。",
        report.added,
        report.updated,
        report.removed,
        report.conflicts.len()
    );
    if !report.conflicts.is_empty() {
        let dest = dir.join(format!("{PEER_CONFLICT_PREFIX}{stamp}.json"));
        let kept = serde_json::to_string_pretty(&remote)
            .ok()
            .is_some_and(|json| write_text_atomic(&dest, &json).is_ok());
        if kept {
            line.push_str(&format!(
                "两边改过同一项，外部那份已另存为 {}。",
                dest.display()
            ));
        } else {
            line.push_str("两边改过同一项，但冲突留档写盘失败，请先手动备份数据目录。");
        }
    }
    if let Some(e) = save_err {
        line.push_str(&format!("合并结果写盘失败（{e}），下次保存会重试。"));
    } else {
        let applied = dir.join(format!("{PEER_APPLIED_PREFIX}{stamp}.json"));
        let _ = fs::rename(&peer, &applied);
        line.push_str(&format!("源文件已改名为 {}。", applied.display()));
    }
    Some(line)
}
