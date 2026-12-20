use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

pub(super) static PTT_ENABLED: AtomicBool = AtomicBool::new(false);
pub(super) static PTT_HELD: AtomicBool = AtomicBool::new(false);
/// Set when the key-down thread has finished opening the device, or failed.
/// Key-up waits on this so it cannot run before the device exists and then
/// leave the microphone open.
pub(super) static OPEN_DONE: AtomicBool = AtomicBool::new(true);
pub(super) static HOOK_STARTED: AtomicBool = AtomicBool::new(false);
pub(super) static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// What the PTT release handler produced.
#[derive(Debug, Clone)]
pub enum VoicePending {
    /// Recognized text to insert.
    Text(String),
    /// Something failed; must be reported, never typed into the focused app.
    Error(String),
}

fn pending() -> &'static Mutex<Option<VoicePending>> {
    static PENDING: OnceLock<Mutex<Option<VoicePending>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(None))
}

pub fn voice_ptt_set_enabled(enabled: bool) {
    PTT_ENABLED.store(enabled, Ordering::SeqCst);
    if enabled {
        hook::ensure_capslock_hook();
        warm_model();
    } else {
        let _ = thread::Builder::new()
            .name("wb-voice-stop".into())
            .spawn(|| {
                crate::voice_record_stop_silent();
                crate::speech_asr_release();
            });
    }
}

/// Load the recognizer ahead of the first release. The microphone stays closed
/// until a key press opens it.
fn warm_model() {
    let _ = thread::Builder::new()
        .name("wb-voice-warm".into())
        .spawn(|| {
            let engine = configured_engine();
            if let Err(err) = crate::speech_warm(&engine) {
                log::warn!("语音模型预热失败：{err:#}");
            }
        });
}

fn configured_engine() -> String {
    wb_store::load_prefs()
        .ok()
        .and_then(|prefs| prefs.voice.engine)
        .filter(|engine| !engine.trim().is_empty())
        .map(|engine| crate::normalize_engine(&engine))
        .filter(|engine| crate::speech_status(engine).is_ok_and(|status| status.ready))
        .unwrap_or_else(crate::speech_active_engine)
}

pub fn voice_ptt_enabled() -> bool {
    PTT_ENABLED.load(Ordering::SeqCst)
}

pub fn voice_ptt_is_held() -> bool {
    PTT_HELD.load(Ordering::SeqCst)
}

/// Take whatever the release handler produced (if anything).
pub fn voice_ptt_take_pending() -> Option<VoicePending> {
    pending().lock().ok()?.take()
}

fn push_text(text: String) {
    if let Ok(mut slot) = pending().lock() {
        *slot = Some(VoicePending::Text(text));
    }
}

pub(super) fn push_error(message: String) {
    if let Ok(mut slot) = pending().lock() {
        *slot = Some(VoicePending::Error(message));
    }
}

/// Open the microphone for the press that just started.
///
/// The device is not touched until this runs. If voice input was switched off
/// while it was opening, the device is closed again and nothing is kept.
pub(super) fn open_input(device: Option<String>) {
    let opened = crate::voice_record_start_with(device.as_deref());
    if let Err(err) = opened {
        PTT_HELD.store(false, Ordering::SeqCst);
        push_error(format!("无法开始录音：{err}"));
    } else if !voice_ptt_enabled() {
        crate::voice_record_stop_silent();
    }
    OPEN_DONE.store(true, Ordering::SeqCst);
}

fn wait_until_input_settled() {
    let deadline = std::time::Instant::now() + Duration::from_secs(9);
    while !OPEN_DONE.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn on_ptt_release() {
    wait_until_input_settled();
    // Prefer the configured engine, but fall back to one that is actually
    // usable so a half-downloaded choice does not make dictation fail silently.
    let engine = configured_engine();
    // Stop waits if the key-down thread is still opening the device, then
    // closes it and keeps only this take.
    let wav = match crate::voice_record_stop_to_wav() {
        Ok(path) => path,
        // Opening failed on the key-down thread, which already reported it.
        Err(err) if err.to_string().contains("没有进行中的录音") => return,
        Err(err) => {
            push_error(format!("录音失败：{err}"));
            return;
        }
    };
    match crate::speech_transcribe(&engine, &wav.to_string_lossy(), None) {
        Ok(text) if !text.trim().is_empty() => {
            let text = text.trim().to_string();
            // Pasting can fail when the focused app blocks synthetic input;
            // keep the text so the UI can show it instead of losing it.
            if voice_ptt_paste(&text).is_err() {
                push_text(text);
            }
        }
        Ok(_) => push_error("（未识别到语音）".into()),
        Err(e) => push_error(format!("语音转写失败：{e}")),
    }
}

mod clipboard;
mod hook;

pub use clipboard::*;

#[cfg(test)]
mod tests {
    use super::*;

    /// Errors must never be treated as text: they would be typed into
    /// whatever window happens to have focus.
    #[test]
    fn error_and_text_stay_separate() {
        push_error("录音失败".into());
        match voice_ptt_take_pending() {
            Some(VoicePending::Error(message)) => assert_eq!(message, "录音失败"),
            other => panic!("expected an error, got {other:?}"),
        }

        push_text("你好".into());
        match voice_ptt_take_pending() {
            Some(VoicePending::Text(text)) => assert_eq!(text, "你好"),
            other => panic!("expected text, got {other:?}"),
        }

        assert!(voice_ptt_take_pending().is_none());
    }

    #[test]
    fn empty_text_is_rejected() {
        assert!(voice_ptt_paste("").is_err());
    }

    /// The clipboard must round-trip exactly: a stray newline here would
    /// accumulate in the user's clipboard on every dictation.
    #[cfg(windows)]
    #[test]
    fn clipboard_round_trips_verbatim() {
        let original = voice_clipboard_read();
        let cases = [
            "single",
            "line1\r\nline2",
            "中文 English 123",
            "quotes ' \" ` and $var 100%",
            "trailing\n",
            "  leading space",
            "emoji 😀",
        ];
        for case in cases {
            voice_clipboard_write(case).expect("write");
            assert_eq!(
                voice_clipboard_read().as_deref(),
                Some(case),
                "clipboard changed content for {case:?}"
            );
        }
        // Leave the machine as we found it.
        if let Some(original) = original {
            let _ = voice_clipboard_write(&original);
        }
    }
}
