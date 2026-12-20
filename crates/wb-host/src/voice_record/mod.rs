//! Push-to-talk microphone capture → 16 kHz mono WAV.
//!
//! The input device stays closed until a recording actually starts, and it is
//! closed again as soon as that recording stops.

use anyhow::{Result, bail};
use cpal::traits::{DeviceTrait, HostTrait};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use wb_store::ensure_data_dir;

struct ActiveRec {
    stop: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<f32>>>,
    rate: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ActiveRec {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

static VOICE_LEVEL: AtomicU32 = AtomicU32::new(0);

/// Recent input level in `0.0..=1.0`, for the settings meter. Zero when idle.
pub fn voice_level() -> f32 {
    f32::from_bits(VOICE_LEVEL.load(Ordering::Relaxed))
}

/// Drop the meter back to silence, e.g. when a PTT press starts.
pub fn voice_level_reset() {
    VOICE_LEVEL.store(0f32.to_bits(), Ordering::Relaxed);
}

/// Open the configured device for `duration` and report the loudest level
/// seen. Used by the settings page so a user has time to actually speak.
///
/// A silent room is *not* an error: the returned level is simply low. Only a
/// device that cannot be opened fails here. The device is closed before this
/// returns.
pub fn voice_probe_level(device: Option<&str>, duration: Duration) -> Result<f32> {
    voice_record_start_with(device)?;
    let result = (|| {
        let deadline = std::time::Instant::now() + duration;
        let mut peak = 0f32;
        let mut blocks = 0u32;
        while std::time::Instant::now() < deadline {
            // `voice_level` holds the peak of the most recent audio block, so
            // the loudest moment must be accumulated rather than read once.
            let level = voice_level();
            if level > 0.0 {
                blocks += 1;
            }
            peak = peak.max(level);
            thread::sleep(Duration::from_millis(25));
        }
        if blocks == 0 {
            bail!("没有收到任何音频数据（设备可能被其它程序占用或权限不足）");
        }
        Ok(peak)
    })();
    voice_record_stop_silent();
    result
}

fn active() -> &'static Mutex<Option<ActiveRec>> {
    static ACTIVE: OnceLock<Mutex<Option<ActiveRec>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(None))
}

/// Serializes open and close so a key-up waits for the device the key-down
/// is still opening, then closes it.
fn session_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn voice_wav_path() -> Result<PathBuf> {
    let dir = ensure_data_dir()?.join("voice");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("ptt-last.wav"))
}

/// Input devices the audio host reports, default device first.
pub fn voice_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|device| device.name().ok());
    let mut names: Vec<String> = host
        .input_devices()
        .map(|devices| devices.filter_map(|device| device.name().ok()).collect())
        .unwrap_or_default();
    if let Some(default_name) = default_name {
        names.retain(|name| name != &default_name);
        names.insert(0, default_name);
    }
    names
}

/// Open `device` (or the default input) and capture until stop.
///
/// Returns once the stream is playing, so the caller knows the device is open.
pub fn voice_record_start_with(device: Option<&str>) -> Result<()> {
    let _guard = session_lock().lock().unwrap();
    start_locked(device)
}

/// Close the input device and drop any samples.
pub fn voice_record_stop_silent() {
    let _guard = session_lock().lock().unwrap();
    close_locked();
    voice_level_reset();
}

/// Close the device and write `data/voice/ptt-last.wav` (16 kHz mono PCM).
pub fn voice_record_stop_to_wav() -> Result<PathBuf> {
    let _guard = session_lock().lock().unwrap();
    let mut rec = active()
        .lock()
        .unwrap()
        .take()
        .ok_or_else(|| anyhow::anyhow!("当前没有进行中的录音"))?;
    rec.stop.store(true, Ordering::SeqCst);
    // Join first so the last callback has landed and the device is closed.
    // The samples lock must not be held across the join.
    if let Some(handle) = rec.thread.take() {
        let _ = handle.join();
    }
    let rate = rec.rate.load(Ordering::SeqCst).max(1);
    let mono = rec.samples.lock().unwrap().clone();
    voice_level_reset();
    if mono.is_empty() {
        bail!("录音为空（请检查麦克风权限与默认输入设备）");
    }
    let path = voice_wav_path()?;
    write_wav_16k(&path, &mono, rate)?;
    Ok(path)
}

mod capture;
#[cfg(test)]
mod tests;
mod wav;

use capture::{close_locked, start_locked};
use wav::write_wav_16k;
