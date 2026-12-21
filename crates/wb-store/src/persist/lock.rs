//! 跨进程文件锁。进程内仍先走对应 mutex，文件锁挡住 MCP / 代理进程。
//! 锁顺序固定为先快照、后偏好，避免界面与工具互相等待。

use super::*;
use std::cell::{Cell, RefCell};
use std::fs::OpenOptions;
use std::sync::MutexGuard;
use std::thread;
use std::time::{Duration, Instant};

pub(super) const STORE_LOCK_FILE: &str = "workbench.lock";
pub(super) const PREFS_LOCK_FILE: &str = "prefs.lock";
const LOCK_WAIT: Duration = Duration::from_secs(8);
const LOCK_RETRY: Duration = Duration::from_millis(20);

pub(super) struct StoreFileLock {
    file: fs::File,
}

impl StoreFileLock {
    pub(super) fn acquire(dir: &Path) -> Result<Self> {
        Self::acquire_named(dir, STORE_LOCK_FILE, "工作台数据文件")
    }

    fn acquire_named(dir: &Path, file_name: &str, label: &str) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("创建数据目录失败: {}", dir.display()))?;
        let path = dir.join(file_name);
        let started = Instant::now();
        loop {
            match open_exclusive(&path) {
                Ok(file) => return Ok(Self { file }),
                Err(err) if started.elapsed() < LOCK_WAIT && is_lock_busy(&err) => {
                    thread::sleep(LOCK_RETRY);
                }
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("无法锁定{label}: {}", path.display()));
                }
            }
        }
    }
}

impl Drop for StoreFileLock {
    fn drop(&mut self) {
        unlock_file(&self.file);
    }
}

pub(super) struct PrefsFileLock {
    file: fs::File,
}

impl PrefsFileLock {
    fn acquire(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("创建数据目录失败: {}", dir.display()))?;
        let path = dir.join(PREFS_LOCK_FILE);
        let started = Instant::now();
        loop {
            match open_exclusive(&path) {
                Ok(file) => return Ok(Self { file }),
                Err(err) if started.elapsed() < LOCK_WAIT && is_lock_busy(&err) => {
                    thread::sleep(LOCK_RETRY);
                }
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("无法锁定偏好设置文件: {}", path.display()));
                }
            }
        }
    }
}

impl Drop for PrefsFileLock {
    fn drop(&mut self) {
        unlock_file(&self.file);
    }
}

thread_local! {
    static STORE_IO_DEPTH: Cell<u32> = const { Cell::new(0) };
    static STORE_IO_HELD: RefCell<Option<(MutexGuard<'static, ()>, StoreFileLock)>> =
        const { RefCell::new(None) };
}

/// 同一线程可重入：工具在 `update_store` 里再读写 prefs 时不会自己卡住。
pub(super) struct StoreIoGuard;

impl Drop for StoreIoGuard {
    fn drop(&mut self) {
        STORE_IO_DEPTH.with(|depth| {
            let next = depth.get().saturating_sub(1);
            depth.set(next);
            if next == 0 {
                STORE_IO_HELD.with(|held| {
                    held.borrow_mut().take();
                });
            }
        });
    }
}

/// 先拿进程内锁，再拿数据目录里的文件锁。调用方必须让返回值活过整段读写。
pub(super) fn acquire_store_io_lock() -> Result<StoreIoGuard> {
    let depth = STORE_IO_DEPTH.with(Cell::get);
    if depth > 0 {
        STORE_IO_DEPTH.with(|cell| cell.set(depth + 1));
        return Ok(StoreIoGuard);
    }
    let guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    let dir = resolve_data_dir()?;
    let file = StoreFileLock::acquire(&dir)?;
    STORE_IO_HELD.with(|held| {
        *held.borrow_mut() = Some((guard, file));
    });
    STORE_IO_DEPTH.with(|cell| cell.set(1));
    Ok(StoreIoGuard)
}

pub(super) struct PrefsIoGuard {
    _store: StoreIoGuard,
    _prefs: MutexGuard<'static, ()>,
    _file: PrefsFileLock,
}

/// 偏好读写：先快照锁，再进程内 prefs 锁，再 `prefs.lock`。
pub(super) fn acquire_prefs_io_lock() -> Result<PrefsIoGuard> {
    let store = acquire_store_io_lock()?;
    let prefs = prefs_lock().lock().unwrap_or_else(|e| e.into_inner());
    let dir = resolve_data_dir()?;
    let file = PrefsFileLock::acquire(&dir)?;
    Ok(PrefsIoGuard {
        _store: store,
        _prefs: prefs,
        _file: file,
    })
}

fn open_exclusive(path: &Path) -> std::io::Result<fs::File> {
    let file = open_lock_file(path)?;
    lock_file(&file)?;
    Ok(file)
}

#[cfg(windows)]
fn open_lock_file(path: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
}

#[cfg(unix)]
fn open_lock_file(path: &Path) -> std::io::Result<fs::File> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
}

#[cfg(not(any(windows, unix)))]
fn open_lock_file(path: &Path) -> std::io::Result<fs::File> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
}

#[cfg(windows)]
fn lock_file(_file: &fs::File) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn lock_file(file: &fs::File) -> std::io::Result<()> {
    use std::os::unix::io::AsRawFd;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(any(windows, unix)))]
fn lock_file(_file: &fs::File) -> std::io::Result<()> {
    Ok(())
}

#[cfg(windows)]
fn unlock_file(_file: &fs::File) {}

#[cfg(unix)]
fn unlock_file(file: &fs::File) {
    use std::os::unix::io::AsRawFd;
    unsafe {
        libc::flock(file.as_raw_fd(), libc::LOCK_UN);
    }
}

#[cfg(not(any(windows, unix)))]
fn unlock_file(_file: &fs::File) {}

fn is_lock_busy(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::PermissionDenied
    ) || err.raw_os_error() == Some(32)
        || err.raw_os_error() == Some(33)
}
