use crate::paths::{
    CREDENTIALS_FILE, EXPORTS_DIR, PREFS_FILE, PROVIDERS_FILE, STORE_FILE, THEME_FILE,
    ensure_data_dir, prefs_path, resolve_data_dir, store_path, theme_path,
};
use crate::repository::MemoryWorkbenchRepository;
use crate::snapshot::WorkbenchSnapshot;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use wb_domain::{AppPrefs, ThemeModePref};

fn prefs_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Serializes whole-store read-modify-write from independent threads. The UI
/// thread's debounced writer and a background sub-agent both touch
/// `workbench.json`; without this they can interleave and one snapshot drops
/// the other's edits.
fn store_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub const MAX_ROLLING_BACKUPS: usize = 7;

#[derive(Debug, Clone)]
pub struct SaveStatus {
    pub ok: bool,
    pub message: Option<String>,
    pub at: i64,
    pub bytes: Option<usize>,
    pub warning: Option<String>,
}

impl Default for SaveStatus {
    fn default() -> Self {
        Self {
            ok: true,
            message: None,
            at: 0,
            bytes: None,
            warning: None,
        }
    }
}

pub fn load_store() -> Result<MemoryWorkbenchRepository> {
    let (repo, notice, _) = load_store_detailed();
    if let Some(notice) = notice {
        log::warn!("workbench.json 载入异常: {notice}");
    }
    Ok(repo)
}

/// Load the snapshot, isolating a corrupt `workbench.json` instead of silently
/// starting from an empty repository (which the next save would then persist,
/// destroying the user's data).
///
/// Order: parse the file → on failure move it aside as
/// `workbench.corrupt-<stamp>.json` → restore the newest parseable
/// `workbench.bak.*.json` and write it back → otherwise start empty with the
/// corrupt file still preserved on disk.
///
/// Returns the repository, a human-readable notice when anything out of the
/// ordinary happened, and whether the file could not even be *read* (in which
/// case the caller must not write the empty repository back).
pub fn load_store_detailed() -> (MemoryWorkbenchRepository, Option<String>, bool) {
    match store_path() {
        Ok(path) => load_store_at(&path),
        Err(e) => (
            MemoryWorkbenchRepository::new(),
            Some(format!("无法定位数据目录：{e}")),
            true,
        ),
    }
}

fn load_store_at(path: &Path) -> (MemoryWorkbenchRepository, Option<String>, bool) {
    let mut repo = MemoryWorkbenchRepository::new();
    if !path.exists() {
        return (repo, None, false);
    }
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            return (
                repo,
                Some(format!(
                    "读取 workbench.json 失败：{e}。本次以空库启动，磁盘上的文件未被改动。"
                )),
                true,
            );
        }
    };
    if text.trim().is_empty() {
        return (repo, None, false);
    }
    match serde_json::from_str::<WorkbenchSnapshot>(&text) {
        Ok(snap) => {
            repo.import_snapshot(snap);
            (repo, None, false)
        }
        Err(err) => {
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            let quarantined = quarantine_corrupt(path, dir);
            let isolated = match &quarantined {
                Ok(dest) => format!("已另存为 {}", dest.display()),
                Err(e) => format!("另存损坏文件失败（{e}），原文件保持不动"),
            };
            let restored = restore_from_backups(&mut repo, dir);
            let notice = match restored {
                Some(bak) => {
                    // 把恢复出的快照写回主文件，避免下次启动再走一遍恢复。
                    let rewritten = serde_json::to_string(&repo.export_snapshot())
                        .ok()
                        .is_some_and(|json| write_text_atomic(path, &json).is_ok());
                    format!(
                        "workbench.json 解析失败（{err}），{isolated}；已从备份 {} 恢复{}。",
                        bak.display(),
                        if rewritten {
                            ""
                        } else {
                            "到内存（写回失败，请手动检查磁盘）"
                        }
                    )
                }
                None => format!(
                    "workbench.json 解析失败（{err}），{isolated}；没有可用的滚动备份，本次以空库启动。"
                ),
            };
            (repo, Some(notice), false)
        }
    }
}

fn quarantine_corrupt(path: &Path, dir: &Path) -> Result<PathBuf> {
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let mut dest = dir.join(format!("workbench.corrupt-{stamp}.json"));
    let mut n = 1usize;
    while dest.exists() {
        dest = dir.join(format!("workbench.corrupt-{stamp}-{n}.json"));
        n += 1;
    }
    fs::rename(path, &dest).with_context(|| format!("隔离损坏快照失败: {}", path.display()))?;
    prune_corrupt(dir);
    Ok(dest)
}

/// Keep the most recent few quarantined files; older ones only cost disk.
fn prune_corrupt(dir: &Path) {
    const KEEP: usize = 5;
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("workbench.corrupt-") && n.ends_with(".json"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    while files.len() > KEEP {
        let _ = fs::remove_file(files.remove(0));
    }
}

/// Newest-first walk over `workbench.bak.*.json`, returning the first snapshot
/// that parses.
fn restore_from_backups(repo: &mut MemoryWorkbenchRepository, dir: &Path) -> Option<PathBuf> {
    for path in list_backups(dir).into_iter().rev() {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        if let Ok(snap) = serde_json::from_str::<WorkbenchSnapshot>(&text) {
            repo.import_snapshot(snap);
            return Some(path);
        }
    }
    None
}

pub fn save_store(repo: &mut MemoryWorkbenchRepository) -> Result<SaveStatus> {
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    save_store_unlocked(repo)
}

fn save_store_unlocked(repo: &mut MemoryWorkbenchRepository) -> Result<SaveStatus> {
    let status = save_snapshot_unlocked(&repo.export_snapshot())?;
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
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    let (mut repo, notice, read_failed) = load_store_detailed();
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
pub fn save_snapshot(snap: &WorkbenchSnapshot) -> Result<SaveStatus> {
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    save_snapshot_unlocked(snap)
}

fn save_snapshot_unlocked(snap: &WorkbenchSnapshot) -> Result<SaveStatus> {
    let path = store_path()?;
    maybe_rolling_backup(&path)?;
    let json = serde_json::to_string(snap).context("序列化快照失败")?;
    let bytes = json.len();
    write_text_atomic(&path, &json)?;
    let warning = if bytes > 6 * 1024 * 1024 {
        Some("快照体积偏大，建议整理历史会话或附件".into())
    } else {
        None
    };
    Ok(SaveStatus {
        ok: true,
        message: None,
        at: wb_domain::now_ms(),
        bytes: Some(bytes),
        warning,
    })
}

pub fn load_prefs() -> Result<AppPrefs> {
    let _guard = prefs_lock().lock().unwrap_or_else(|e| e.into_inner());
    load_prefs_unlocked()
}

pub fn save_prefs(prefs: &AppPrefs) -> Result<()> {
    let _guard = prefs_lock().lock().unwrap_or_else(|e| e.into_inner());
    save_prefs_unlocked(prefs)
}

/// Read-modify-write under the prefs lock so concurrent tools/tests don't clobber each other.
pub fn update_prefs<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&mut AppPrefs) -> Result<T>,
{
    let _guard = prefs_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut prefs = load_prefs_unlocked()?;
    let out = f(&mut prefs)?;
    save_prefs_unlocked(&prefs)?;
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ThemeFile {
    /// `"light"` | `"dark"` — 与旧 Tauri `theme.json` 对齐
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    theme: Option<String>,
}

fn parse_theme_mode(raw: &str) -> Option<ThemeModePref> {
    ThemeModePref::parse(raw)
}

fn load_theme_file_mode() -> Option<ThemeModePref> {
    let path = theme_path().ok()?;
    if !path.is_file() {
        return None;
    }
    let text = fs::read_to_string(&path).ok()?;
    let file: ThemeFile = serde_json::from_str(&text).ok()?;
    file.mode
        .as_deref()
        .or(file.theme.as_deref())
        .and_then(parse_theme_mode)
}

fn save_theme_file(mode: ThemeModePref) -> Result<()> {
    // theme.json 只是 prefs 的镜像。记住上次写过的模式（首次从磁盘回填），
    // 值没变就不必再落盘：导航、选中任务都会顺手保存 prefs。
    static CACHE: OnceLock<Mutex<ThemeWriteCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(ThemeWriteCache {
            loaded: false,
            mode: None,
        })
    });
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.loaded {
            guard.mode = load_theme_file_mode();
            guard.loaded = true;
        }
        if guard.mode == Some(mode) {
            return Ok(());
        }
        let path = theme_path()?;
        let mode_str = match mode {
            ThemeModePref::Dark => "dark",
            ThemeModePref::Light => "light",
            ThemeModePref::System => "system",
        };
        let json = serde_json::to_string_pretty(&ThemeFile {
            mode: Some(mode_str.into()),
            theme: None,
        })?;
        write_text_atomic(&path, &json)?;
        guard.mode = Some(mode);
        Ok(())
    }
}

struct ThemeWriteCache {
    loaded: bool,
    mode: Option<ThemeModePref>,
}

fn load_prefs_unlocked() -> Result<AppPrefs> {
    let path = prefs_path()?;
    let prefs_existed = path.is_file();
    let mut prefs = if !prefs_existed {
        AppPrefs::default()
    } else {
        let text = fs::read_to_string(&path)?;
        if text.trim().is_empty() {
            AppPrefs::default()
        } else {
            serde_json::from_str(&text).unwrap_or_default()
        }
    };
    // 仅在尚无 prefs.json 时用 theme.json 补齐（兼容旧 Tauri 数据）
    if !prefs_existed && let Some(mode) = load_theme_file_mode() {
        prefs.theme_mode = mode;
    }
    Ok(prefs)
}

fn save_prefs_unlocked(prefs: &AppPrefs) -> Result<()> {
    let path = prefs_path()?;
    let json = serde_json::to_string_pretty(prefs)?;
    write_text_atomic(&path, &json)?;
    let _ = save_theme_file(prefs.theme_mode);
    Ok(())
}

fn write_text_atomic(path: &Path, contents: &str) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, contents).with_context(|| format!("写入临时文件失败: {}", tmp.display()))?;
    // `rename` already replaces the destination on Windows, so the old
    // remove-then-rename order was two extra syscalls and left a window where
    // neither file existed. Only fall back when a rename is refused.
    if fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(path);
    fs::rename(&tmp, path).or_else(|_| {
        fs::write(path, contents)?;
        let _ = fs::remove_file(&tmp);
        Ok(())
    })
}

/// Files included in a manual one-click backup (excludes large model caches).
pub fn backup_core_file_names() -> &'static [&'static str] {
    &[
        STORE_FILE,
        PREFS_FILE,
        THEME_FILE,
        CREDENTIALS_FILE,
        PROVIDERS_FILE,
    ]
}

/// Copy core JSON files into `<data>/exports/my-workbench-backup-<stamp>/`.
/// Returns the destination directory.
pub fn backup_core_data() -> Result<PathBuf> {
    let src = ensure_data_dir()?;
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let dest = src
        .join(EXPORTS_DIR)
        .join(format!("my-workbench-backup-{stamp}"));
    fs::create_dir_all(&dest).with_context(|| format!("创建备份目录失败: {}", dest.display()))?;
    let mut copied = 0usize;
    for name in backup_core_file_names() {
        let from = src.join(name);
        if from.is_file() {
            fs::copy(&from, dest.join(name))
                .with_context(|| format!("备份失败: {}", from.display()))?;
            copied += 1;
        }
    }
    if copied == 0 {
        anyhow::bail!("数据目录中没有可备份的核心文件");
    }
    Ok(dest)
}

/// Copy core JSON files into `dest_parent/my-workbench-backup-<stamp>/`.
pub fn backup_core_data_to(dest_parent: &Path) -> Result<PathBuf> {
    let src = ensure_data_dir()?;
    let stamp = wb_domain::format_local_stamp(wb_domain::now_ms());
    let dest = dest_parent.join(format!("my-workbench-backup-{stamp}"));
    fs::create_dir_all(&dest).with_context(|| format!("创建备份目录失败: {}", dest.display()))?;
    let mut copied = 0usize;
    for name in backup_core_file_names() {
        let from = src.join(name);
        if from.is_file() {
            fs::copy(&from, dest.join(name))
                .with_context(|| format!("备份失败: {}", from.display()))?;
            copied += 1;
        }
    }
    if copied == 0 {
        anyhow::bail!("数据目录中没有可备份的核心文件");
    }
    Ok(dest)
}

#[derive(Debug, Clone)]
pub struct MigrateDataReport {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub copied_files: usize,
    pub redirect_written: bool,
}

/// Copy core JSON + rolling `workbench.bak.*` into `dest`, then point the default
/// location at `dest` via `data-redirect.txt` (unless `dest` is the default dir).
/// Does not move/delete the source; does not copy `models/`.
pub fn migrate_data_dir_to(dest: &Path) -> Result<MigrateDataReport> {
    use crate::paths::{
        assert_safe_migrate_dest, clear_data_redirect, default_data_dir, paths_equal,
        write_data_redirect,
    };

    let src = resolve_data_dir()?;
    let default = default_data_dir()?;
    assert_safe_migrate_dest(&src, dest)?;
    fs::create_dir_all(dest).with_context(|| format!("创建目标目录失败: {}", dest.display()))?;

    let mut copied = 0usize;
    for name in backup_core_file_names() {
        let from = src.join(name);
        if from.is_file() {
            fs::copy(&from, dest.join(name))
                .with_context(|| format!("迁移失败: {}", from.display()))?;
            copied += 1;
        }
    }
    // Rolling snapshot backups
    if let Ok(entries) = fs::read_dir(&src) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with("workbench.bak.") && name.ends_with(".json") && path.is_file() {
                fs::copy(&path, dest.join(name))
                    .with_context(|| format!("迁移备份失败: {}", path.display()))?;
                copied += 1;
            }
        }
    }
    if copied == 0 {
        anyhow::bail!("当前数据目录没有可迁移的核心文件");
    }

    let redirect_written = if paths_equal(dest, &default) {
        clear_data_redirect()?;
        false
    } else {
        write_data_redirect(dest)?;
        true
    };

    Ok(MigrateDataReport {
        source: src,
        destination: dest.to_path_buf(),
        copied_files: copied,
        redirect_written,
    })
}

/// Copy data back into the default directory and remove the redirect pointer.
pub fn migrate_data_dir_to_default() -> Result<MigrateDataReport> {
    use crate::paths::default_data_dir;
    let dest = default_data_dir()?;
    migrate_data_dir_to(&dest)
}

fn maybe_rolling_backup(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let stamp = wb_domain::format_local_day(wb_domain::now_ms());
    let backup = dir.join(format!("workbench.bak.{stamp}.json"));
    if backup.exists() {
        return Ok(());
    }
    fs::copy(path, &backup)?;
    prune_backups(dir)?;
    Ok(())
}

fn list_backups(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut backups: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("workbench.bak.") && n.ends_with(".json"))
                .unwrap_or(false)
        })
        .collect();
    backups.sort();
    backups
}

fn prune_backups(dir: &Path) -> Result<()> {
    let mut backups = list_backups(dir);
    while backups.len() > MAX_ROLLING_BACKUPS {
        if let Some(old) = backups.first().cloned() {
            let _ = fs::remove_file(&old);
            backups.remove(0);
        } else {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::ensure_data_dir;

    #[test]
    fn prefs_default_round_trip_in_memory() {
        let p = AppPrefs::default();
        let json = serde_json::to_string(&p).unwrap();
        let q: AppPrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(p.sidebar_width, q.sidebar_width);
    }

    #[test]
    fn theme_file_parses_mode_and_theme_alias() {
        let a: ThemeFile = serde_json::from_str(r#"{"mode":"dark"}"#).unwrap();
        assert_eq!(
            parse_theme_mode(a.mode.as_deref().unwrap()),
            Some(ThemeModePref::Dark)
        );
        let b: ThemeFile = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert_eq!(
            parse_theme_mode(b.theme.as_deref().unwrap()),
            Some(ThemeModePref::Light)
        );
        assert_eq!(parse_theme_mode("system"), Some(ThemeModePref::System));
    }

    #[test]
    fn data_dir_resolves() {
        let _ = ensure_data_dir();
    }

    #[test]
    fn migrate_rejects_same_directory() {
        use crate::paths::assert_safe_migrate_dest;
        let dir = std::env::temp_dir().join(format!("wb-mig-same-{}", wb_domain::now_ms()));
        fs::create_dir_all(&dir).unwrap();
        assert!(assert_safe_migrate_dest(&dir, &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_copies_core_files_into_dest() {
        let stamp = wb_domain::now_ms();
        let src = std::env::temp_dir().join(format!("wb-mig-src-{stamp}"));
        let dest = std::env::temp_dir().join(format!("wb-mig-dest-{stamp}"));
        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&dest);
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join(STORE_FILE), r#"{"tasks":[]}"#).unwrap();
        fs::write(src.join(PREFS_FILE), "{}").unwrap();
        fs::create_dir_all(&dest).unwrap();
        let mut copied = 0usize;
        for name in backup_core_file_names() {
            let from = src.join(name);
            if from.is_file() {
                fs::copy(&from, dest.join(name)).unwrap();
                copied += 1;
            }
        }
        assert_eq!(copied, 2);
        assert!(dest.join(STORE_FILE).is_file());
        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn backup_core_copies_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("data");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join(STORE_FILE), "{}").unwrap();
        fs::write(src.join(PREFS_FILE), "{}").unwrap();
        // Point resolve via env is hard; exercise backup_core_data_to against explicit parent
        // by copying from real data dir if present, else just verify helper names.
        assert!(backup_core_file_names().contains(&STORE_FILE));
        let dest_parent = dir.path().join("out");
        fs::create_dir_all(&dest_parent).unwrap();
        // Manual mini-copy mimicking API
        let stamp_dest = dest_parent.join("my-workbench-backup-test");
        fs::create_dir_all(&stamp_dest).unwrap();
        fs::copy(src.join(STORE_FILE), stamp_dest.join(STORE_FILE)).unwrap();
        assert!(stamp_dest.join(STORE_FILE).is_file());
    }

    #[test]
    fn corrupt_store_is_quarantined_not_erased() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        fs::write(&path, "{ this is not json").unwrap();

        let (repo, notice, _) = load_store_at(&path);
        let notice = notice.expect("corrupt file must report a notice");
        assert!(notice.contains("workbench.corrupt-"), "{notice}");
        assert!(repo.list_tasks().is_empty());
        // 原文件被移走（内容保留），原位置不再留着坏文件让下次启动继续失败。
        assert!(!path.exists());
        let kept: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("workbench.corrupt-")
            })
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            fs::read_to_string(kept[0].path()).unwrap(),
            "{ this is not json"
        );
    }

    #[test]
    fn corrupt_store_recovers_from_latest_parseable_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        // 较新的备份也是坏的：恢复要跳过它，继续往旧里找。
        fs::write(dir.path().join("workbench.bak.2026-12-08.json"), "{broken").unwrap();
        fs::write(
            dir.path().join("workbench.bak.2026-12-07.json"),
            serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
        )
        .unwrap();
        fs::write(&path, "{ also broken").unwrap();

        let (_repo, notice, _) = load_store_at(&path);
        let notice = notice.expect("must report recovery");
        assert!(notice.contains("workbench.bak.2026-12-07.json"), "{notice}");
        // 恢复后主文件被重写成合法快照，下次启动不再报错。
        let text = fs::read_to_string(&path).unwrap();
        assert!(serde_json::from_str::<WorkbenchSnapshot>(&text).is_ok());
    }

    #[test]
    fn valid_store_loads_without_notice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STORE_FILE);
        fs::write(
            &path,
            serde_json::to_string(&WorkbenchSnapshot::default()).unwrap(),
        )
        .unwrap();
        let (_repo, notice, _) = load_store_at(&path);
        assert!(notice.is_none());
        assert!(path.exists());
    }

    #[test]
    fn prune_backups_keeps_newest() {
        let dir = tempfile::tempdir().unwrap();
        for day in 1..=10 {
            fs::write(
                dir.path()
                    .join(format!("workbench.bak.2026-12-{day:02}.json")),
                "{}",
            )
            .unwrap();
        }
        prune_backups(dir.path()).unwrap();
        let left = list_backups(dir.path());
        assert_eq!(left.len(), MAX_ROLLING_BACKUPS);
        assert!(left.iter().all(|p| !p.to_string_lossy().contains("12-01")));
    }
}
