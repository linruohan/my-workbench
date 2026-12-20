//! CapsLock 按住说话的键盘钩子。

use super::{
    HOOK_HANDLE, HOOK_STARTED, OPEN_DONE, PTT_HELD, on_ptt_release, open_input, push_error,
    voice_ptt_enabled,
};
use anyhow::Result;
use std::sync::atomic::Ordering;
use std::thread;

pub(super) fn ensure_capslock_hook() {
    if HOOK_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(windows)]
    {
        let _ = thread::Builder::new().name("wb-ptt-hook".into()).spawn(|| {
            if let Err(e) = run_capslock_hook() {
                log::warn!("CapsLock PTT hook failed: {e}");
                HOOK_STARTED.store(false, Ordering::SeqCst);
            }
        });
    }
}

#[cfg(windows)]
fn run_capslock_hook() -> Result<()> {
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CAPITAL;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, SetWindowsHookExW, WH_KEYBOARD_LL,
        WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            if info.vkCode == VK_CAPITAL as u32 {
                let down = wparam == WM_KEYDOWN as usize || wparam == WM_SYSKEYDOWN as usize;
                let up = wparam == WM_KEYUP as usize || wparam == WM_SYSKEYUP as usize;
                if down && voice_ptt_enabled() && !PTT_HELD.load(Ordering::SeqCst) {
                    PTT_HELD.store(true, Ordering::SeqCst);
                    OPEN_DONE.store(false, Ordering::SeqCst);
                    crate::voice_level_reset();
                    let spawned = thread::Builder::new()
                        .name("wb-voice-open".into())
                        .spawn(|| {
                            let device = wb_store::load_prefs()
                                .ok()
                                .and_then(|prefs| prefs.voice.input_device);
                            open_input(device);
                        });
                    if spawned.is_err() {
                        OPEN_DONE.store(true, Ordering::SeqCst);
                        PTT_HELD.store(false, Ordering::SeqCst);
                        push_error("无法开始录音".into());
                    }
                }
                if up && voice_ptt_enabled() && PTT_HELD.swap(false, Ordering::SeqCst) {
                    let _ = thread::spawn(on_ptt_release);
                }
                return 1;
            }
        }
        let hook = HOOK_HANDLE.load(Ordering::SeqCst) as *mut std::ffi::c_void;
        unsafe { CallNextHookEx(hook, code, wparam, lparam) }
    }

    let hook =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0) };
    if hook.is_null() {
        anyhow::bail!("SetWindowsHookExW failed");
    }
    HOOK_HANDLE.store(hook as isize, Ordering::SeqCst);
    unsafe {
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
    }
    Ok(())
}
