//! 听写结果写入剪贴板并粘贴。

use anyhow::Result;
use std::thread;
use std::time::Duration;

/// Insert text into the focused app through the clipboard.
///
/// The previous clipboard content is restored afterwards, and nothing is typed
/// unless setting the clipboard actually succeeded.
pub fn voice_ptt_paste(text: &str) -> Result<()> {
    #[cfg(windows)]
    {
        if text.is_empty() {
            anyhow::bail!("没有可粘贴的文本");
        }
        let previous = read_clipboard();
        write_clipboard(text)?;
        // Let the clipboard settle before the synthetic keystroke.
        thread::sleep(Duration::from_millis(20));
        send_ctrl_v();
        thread::sleep(Duration::from_millis(150));
        // Restore what the user had copied before, so PTT is not destructive.
        if let Some(previous) = previous.filter(|text| !text.is_empty()) {
            let _ = write_clipboard(&previous);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        anyhow::bail!("voice_ptt_paste 仅在 Windows 实现");
    }
}

#[cfg(windows)]
fn read_clipboard() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    // Another process may hold the clipboard briefly; retry instead of failing.
    for attempt in 0..10 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            let handle = unsafe { GetClipboardData(CF_UNICODETEXT as u32) };
            if handle.is_null() {
                unsafe { CloseClipboard() };
                return None;
            }
            let ptr = unsafe { GlobalLock(handle) };
            if ptr.is_null() {
                unsafe { CloseClipboard() };
                return None;
            }
            // UTF-16, NUL-terminated.
            let mut len = 0usize;
            unsafe {
                while *(ptr as *const u16).add(len) != 0 {
                    len += 1;
                    if len > 8 * 1024 * 1024 {
                        break;
                    }
                }
                let slice = std::slice::from_raw_parts(ptr as *const u16, len);
                let text = String::from_utf16_lossy(slice);
                GlobalUnlock(handle);
                CloseClipboard();
                return (!text.is_empty()).then_some(text);
            }
        }
        thread::sleep(Duration::from_millis(20 + attempt * 10));
    }
    None
}

#[cfg(windows)]
fn write_clipboard(text: &str) -> Result<()> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    let mut opened = false;
    for attempt in 0..10 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        thread::sleep(Duration::from_millis(20 + attempt * 10));
    }
    if !opened {
        anyhow::bail!("剪贴板被其它程序占用");
    }

    // Keep the clipboard open until the data is handed over, then close.
    let result = (|| -> Result<()> {
        if unsafe { EmptyClipboard() } == 0 {
            anyhow::bail!("清空剪贴板失败");
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) };
        if handle.is_null() {
            anyhow::bail!("分配剪贴板内存失败");
        }
        let ptr = unsafe { GlobalLock(handle) };
        if ptr.is_null() {
            anyhow::bail!("锁定剪贴板内存失败");
        }
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
            GlobalUnlock(handle);
        }
        // On success the system owns the handle; do not free it ourselves.
        if unsafe { SetClipboardData(CF_UNICODETEXT as u32, handle) }.is_null() {
            anyhow::bail!("写入剪贴板失败");
        }
        Ok(())
    })();

    unsafe { CloseClipboard() };
    result
}

#[cfg(windows)]
fn send_ctrl_v() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        KEYEVENTF_KEYUP, VK_CONTROL, keybd_event,
    };
    const VK_V: u8 = b'V';
    unsafe {
        keybd_event(VK_CONTROL as u8, 0, 0, 0);
        keybd_event(VK_V, 0, 0, 0);
        keybd_event(VK_V, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_CONTROL as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

/// Read the Windows clipboard, for diagnostics and tests.
pub fn voice_clipboard_read() -> Option<String> {
    #[cfg(windows)]
    {
        read_clipboard()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Write the Windows clipboard, for diagnostics and tests.
pub fn voice_clipboard_write(text: &str) -> Result<()> {
    #[cfg(windows)]
    {
        write_clipboard(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        anyhow::bail!("仅 Windows 支持")
    }
}
