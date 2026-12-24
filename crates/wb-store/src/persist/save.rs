//! 快照保存、归档与磁盘合并。

use super::*;

pub fn save_store(repo: &mut MemoryWorkbenchRepository) -> Result<SaveStatus> {
    let _io = acquire_store_io_lock()?;
    save_store_unlocked(repo)
}

fn save_store_unlocked(repo: &mut MemoryWorkbenchRepository) -> Result<SaveStatus> {
    let serial = repo.agent_messages_serial();
    let snapshot = repo.export_snapshot_for_save();
    let status = save_snapshot_unlocked(snapshot, serial)?;
    repo.clear_dirty();
    Ok(status)
}

/// Read-modify-write the on-disk store under a process-wide lock.
///
/// Background workers (sub-agents, MCP tools) must use this instead of
/// `load_store()` + `save_store()`: writing back a whole snapshot taken minutes
/// earlier silently discards everything the UI changed in the meantime.
///
/// Keep `f` short — it runs while the store lock is held. Long work belongs on a
/// private copy, merging only its own rows back here afterwards.
pub fn update_store<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&mut MemoryWorkbenchRepository) -> T,
{
    let _io = acquire_store_io_lock()?;
    let (mut repo, notice, read_failed) = load_store_detailed_unlocked();
    if let Some(notice) = notice {
        log::warn!("更新快照前载入异常: {notice}");
    }
    if read_failed {
        // 读不到就不再写：用空库盖掉一份暂时读不了的文件是纯损失。
        anyhow::bail!("workbench.json 当前不可读，已跳过写入");
    }
    let out = f(&mut repo);
    if repo.is_dirty() {
        save_store_unlocked(&mut repo)?;
    }
    Ok(out)
}

/// Serialize and write a snapshot without touching the in-memory dirty flag.
///
/// `agent_messages_serial` is [`MemoryWorkbenchRepository::agent_messages_serial`]
/// of the repository the snapshot came from: the transcript file is rewritten
/// only when it is newer than what is already on disk.
/// 一次「归档旧完成任务」的结果。
pub struct TaskArchiveReport {
    /// 移出仓库的任务数（含子任务）。
    pub archived: usize,
    /// 留档文件；没有可归档任务时为 `None`。
    pub path: Option<PathBuf>,
    /// 留档文件字节数。
    pub bytes: usize,
}

/// 把完成时间早于 `cutoff_ms` 的任务（整棵子树都达标才算）移出仓库，
/// 先写一份留档到 `<数据>/archive/done-tasks-<stamp>.json`，再 `delete_task`
/// （带删除墓碑，多设备同步时不会把旧任务又带回来）。
///
/// 调用方持有权威仓库后自行落盘。界面路径应先在后台写留档，再删内存里的任务。
pub fn archive_done_tasks(
    repo: &mut MemoryWorkbenchRepository,
    cutoff_ms: i64,
) -> Result<TaskArchiveReport> {
    let dir = resolve_data_dir()?;
    archive_done_tasks_into(&dir, repo, cutoff_ms)
}

/// Same as [`archive_done_tasks`], but with an explicit data directory (tests / migrations).
pub fn archive_done_tasks_into(
    data_dir: &Path,
    repo: &mut MemoryWorkbenchRepository,
    cutoff_ms: i64,
) -> Result<TaskArchiveReport> {
    let tasks = repo.archivable_done_tasks(cutoff_ms);
    let report = write_done_tasks_archive_into(data_dir, &tasks, cutoff_ms)?;
    for task in &tasks {
        repo.delete_task(&task.id);
    }
    Ok(report)
}

/// 把已选出的完成任务写成归档文件，不改仓库。没有任务时返回空报告。
pub fn write_done_tasks_archive(tasks: &[Task], cutoff_ms: i64) -> Result<TaskArchiveReport> {
    let dir = resolve_data_dir()?;
    write_done_tasks_archive_into(&dir, tasks, cutoff_ms)
}

fn write_done_tasks_archive_into(
    data_dir: &Path,
    tasks: &[Task],
    cutoff_ms: i64,
) -> Result<TaskArchiveReport> {
    if tasks.is_empty() {
        return Ok(TaskArchiveReport {
            archived: 0,
            path: None,
            bytes: 0,
        });
    }
    let dir = data_dir.join(ARCHIVE_DIR);
    fs::create_dir_all(&dir).with_context(|| format!("创建归档目录失败: {}", dir.display()))?;
    let now = crate::now_ms();
    let stamp = wb_domain::format_local_stamp(now);
    let path = dir.join(format!("done-tasks-{stamp}.json"));
    let payload = DoneTasksArchive {
        archived_at: now,
        cutoff_ms,
        tasks,
    };
    let json = serde_json::to_string_pretty(&payload).context("序列化归档任务失败")?;
    write_text_atomic(&path, &json)?;
    Ok(TaskArchiveReport {
        archived: tasks.len(),
        path: Some(path),
        bytes: json.len(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DoneTasksArchive<'a> {
    archived_at: i64,
    cutoff_ms: i64,
    tasks: &'a [Task],
}

pub fn save_snapshot(snap: WorkbenchSnapshot, agent_messages_serial: u64) -> Result<SaveStatus> {
    let _io = acquire_store_io_lock()?;
    save_snapshot_unlocked(snap, agent_messages_serial)
}

fn save_snapshot_unlocked(snap: WorkbenchSnapshot, messages_serial: u64) -> Result<SaveStatus> {
    let path = store_path()?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let snap = reconcile_snapshot_with_disk(dir, snap);
    save_snapshot_into(dir, snap, messages_serial)
}

/// 把磁盘上后台写进去的增量并进即将落盘的快照，避免 UI 内存副本盖掉子智能体结果。
///
/// 消息所有权：UI 若正在重写某些会话分片，这些会话以即将写入的快照为准；
/// 其余会话从磁盘补齐。索引字段按既有合并内核处理。
pub(in crate::persist) fn reconcile_snapshot_with_disk(
    dir: &Path,
    mut snap: WorkbenchSnapshot,
) -> WorkbenchSnapshot {
    let path = dir.join(STORE_FILE);
    if !path.exists() {
        return snap;
    }
    let (disk, _, failed) = load_store_at(&path);
    if failed {
        return snap;
    }
    let mut remote = disk.export_snapshot();
    let ui_owns_messages = snap.rewrite_all_messages
        || !snap.dirty_message_threads.is_empty()
        || !snap.agent_messages.is_empty();
    if !ui_owns_messages {
        remote.agent_messages.clear();
        snap.agent_messages.clear();
    } else if snap.rewrite_all_messages {
        remote.agent_messages.clear();
    } else {
        let owned: std::collections::HashSet<&str> = snap
            .dirty_message_threads
            .iter()
            .map(String::as_str)
            .collect();
        remote
            .agent_messages
            .retain(|message| !owned.contains(message.thread_id.as_str()));
    }
    crate::sync::merge_snapshot(&mut snap, remote);
    snap
}

/// 读出磁盘仓库，供随后在不持文件锁的情况下合并。
///
/// 等 `workbench.lock` 和解析 `workbench.json` 都在这里做完；调用方不要
/// 在握着界面状态锁时调用。
pub fn load_store_for_merge() -> Result<MemoryWorkbenchRepository> {
    let _io = acquire_store_io_lock()?;
    let path = store_path()?;
    let (disk, notice, failed) = load_store_at(&path);
    if let Some(notice) = notice {
        log::warn!("合并磁盘快照前载入异常: {notice}");
    }
    if failed {
        anyhow::bail!("workbench.json 当前不可读，已跳过合并");
    }
    Ok(disk)
}

/// 把已经读出的磁盘仓库合并进内存副本。有新增或更新时返回 `true`。
pub fn merge_loaded_disk_into_repo(
    repo: &mut MemoryWorkbenchRepository,
    disk: &MemoryWorkbenchRepository,
) -> bool {
    let before_ids: std::collections::HashSet<String> = repo
        .list_agent_messages()
        .into_iter()
        .map(|message| message.id)
        .collect();
    let was_dirty = repo.is_dirty();
    // import_snapshot 会把正文代次重设成磁盘值，并清掉脏标记。保存前若内存
    // 里还有未落盘的会话正文，必须把这两项记下来，否则随后会按「侧文件已是
    // 最新」只写索引，把刚改过的消息丢掉。
    let messages_were_dirty = repo.agent_messages_serial() != messages_serial_on_disk();
    let mut local = repo.export_snapshot();
    let report = crate::sync::merge_snapshot(&mut local, disk.export_snapshot());
    let changed =
        report.added + report.updated + report.removed > 0 || !report.conflicts.is_empty();
    if !changed {
        return false;
    }
    let disk_ids: std::collections::HashSet<String> = disk
        .list_agent_messages()
        .into_iter()
        .map(|message| message.id)
        .collect();
    let memory_has_unwritten = before_ids.iter().any(|id| !disk_ids.contains(id));
    repo.import_snapshot(local);
    if messages_were_dirty || memory_has_unwritten {
        repo.mark_agent_messages_dirty();
    }
    if was_dirty || messages_were_dirty || memory_has_unwritten {
        repo.mark_dirty();
    }
    true
}

/// 把磁盘上的后台写入合并进内存仓库。有新增或更新时返回 `true`。
///
/// 保存前和定时 tick 在后台调用：子智能体经 [`update_store`] 写盘后，
/// 内存副本不会自动看见那些行，下一次整份保存就会把它们盖掉。
pub fn merge_disk_into_repo(repo: &mut MemoryWorkbenchRepository) -> Result<bool> {
    let disk = load_store_for_merge()?;
    Ok(merge_loaded_disk_into_repo(repo, &disk))
}

/// Same as [`save_snapshot_unlocked`] but into an explicit data directory, so tests
/// can exercise the two-file save (index + transcript sidecar) without touching the
/// user's real data dir. The production path resolves `store_path()` and calls this.
pub(crate) fn save_snapshot_into(
    dir: &Path,
    mut snap: WorkbenchSnapshot,
    messages_serial: u64,
) -> Result<SaveStatus> {
    let path = dir.join(STORE_FILE);
    // 主快照永远不带消息；消息只走按会话分片的侧文件。
    let messages = std::mem::take(&mut snap.agent_messages);
    let dirty_threads = std::mem::take(&mut snap.dirty_message_threads);
    let rewrite_all = std::mem::take(&mut snap.rewrite_all_messages);
    let legacy_exists = dir.join(AGENT_MESSAGES_FILE).is_file();
    let serial_changed = messages_serial != messages_serial_on_disk();
    // 没有逐线程脏信息但整体代次变了（写盘失败重试 / 外部快照）：按全量重写。
    let rewrite_all = rewrite_all
        || legacy_exists
        || (serial_changed && dirty_threads.is_empty() && !messages.is_empty());
    let want_write = rewrite_all || !dirty_threads.is_empty();
    // 先写会话，再写主快照：主文件是“最新状态”的入口，最后落盘才能保证
    // 崩溃时看到的是「旧会话 + 新索引」而不是「新索引 + 旧会话」。
    let mut messages_bytes = 0usize;
    if want_write {
        messages_bytes = write_transcripts(dir, messages, &dirty_threads, rewrite_all)?;
        LAST_WRITTEN_MESSAGES_SERIAL.store(messages_serial, Ordering::SeqCst);
    }
    maybe_daily_backup(&path, MAIN_BACKUP_PREFIX)?;
    let json = serde_json::to_string(&snap).context("序列化快照失败")?;
    let bytes = json.len();
    write_text_atomic(&path, &json)?;
    let warning = if bytes + messages_bytes > 6 * 1024 * 1024 {
        Some("快照体积偏大，建议整理历史会话或附件".into())
    } else {
        None
    };
    Ok(SaveStatus {
        ok: true,
        message: None,
        at: crate::now_ms(),
        bytes: Some(bytes + messages_bytes),
        warning,
    })
}
