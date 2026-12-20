//! 打开麦克风并采集单声道样本。

use super::{ActiveRec, VOICE_LEVEL, active};
use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub(super) fn start_locked(device: Option<&str>) -> Result<()> {
    close_locked();
    let stop = Arc::new(AtomicBool::new(false));
    let samples = Arc::new(Mutex::new(Vec::<f32>::new()));
    let rate = Arc::new(AtomicU32::new(16_000));
    let (tx, rx) = mpsc::channel();
    let stop_t = stop.clone();
    let samples_t = samples.clone();
    let rate_t = rate.clone();
    let device = device.map(str::to_string);

    let handle = thread::Builder::new()
        .name("wb-voice-rec".into())
        .spawn(move || {
            if let Err(err) = run_capture(stop_t, samples_t, rate_t, device, tx.clone()) {
                log::warn!("voice capture ended: {err:#}");
                let _ = tx.send(Err(format!("{err:#}")));
            }
        })
        .context("启动录音线程失败")?;

    match rx.recv_timeout(Duration::from_secs(8)) {
        Ok(Ok(())) => {
            *active().lock().unwrap() = Some(ActiveRec {
                stop,
                samples,
                rate,
                thread: Some(handle),
            });
            Ok(())
        }
        Ok(Err(err)) => {
            stop.store(true, Ordering::SeqCst);
            let _ = handle.join();
            bail!(err);
        }
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            let _ = handle.join();
            bail!("打开麦克风超时");
        }
    }
}

pub(super) fn close_locked() {
    let previous = active().lock().unwrap().take();
    drop(previous);
}

fn run_capture(
    stop: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<f32>>>,
    rate: Arc<AtomicU32>,
    device_name: Option<String>,
    ready_tx: mpsc::Sender<std::result::Result<(), String>>,
) -> Result<()> {
    let host = cpal::default_host();
    let device = match device_name.as_deref() {
        Some(wanted) => host
            .input_devices()
            .ok()
            .and_then(|devices| {
                devices
                    .into_iter()
                    .find(|device| device.name().is_ok_and(|name| name == wanted))
            })
            .or_else(|| host.default_input_device()),
        None => host.default_input_device(),
    }
    .ok_or_else(|| anyhow::anyhow!("没有可用的麦克风设备"))?;
    let supported = device
        .default_input_config()
        .context("读取麦克风配置失败")?;
    rate.store(supported.sample_rate().0, Ordering::SeqCst);
    let channels = supported.channels().max(1) as usize;
    let config: cpal::StreamConfig = supported.clone().into();
    let err_fn = |err| log::warn!("cpal input error: {err}");

    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &config,
            {
                let samples = samples.clone();
                move |data: &[f32], _| push_mono(data, channels, &samples)
            },
            err_fn,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_input_stream(
            &config,
            {
                let samples = samples.clone();
                move |data: &[i16], _| {
                    let f: Vec<f32> = data.iter().map(|&sample| sample as f32 / 32768.0).collect();
                    push_mono(&f, channels, &samples);
                }
            },
            err_fn,
            None,
        )?,
        cpal::SampleFormat::U16 => device.build_input_stream(
            &config,
            {
                let samples = samples.clone();
                move |data: &[u16], _| {
                    let f: Vec<f32> = data
                        .iter()
                        .map(|&sample| (sample as f32 / 32768.0) - 1.0)
                        .collect();
                    push_mono(&f, channels, &samples);
                }
            },
            err_fn,
            None,
        )?,
        other => bail!("不支持的采样格式：{other}"),
    };
    stream.play()?;
    let _ = ready_tx.send(Ok(()));
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(15));
    }
    drop(stream);
    Ok(())
}

fn push_mono(data: &[f32], channels: usize, samples: &Mutex<Vec<f32>>) {
    let mut peak = 0f32;
    let mut guard = samples.lock().unwrap();
    if channels <= 1 {
        for &sample in data {
            peak = peak.max(sample.abs());
        }
        guard.extend_from_slice(data);
    } else {
        for frame in data.chunks(channels) {
            let sum: f32 = frame.iter().copied().sum();
            let mono = sum / frame.len() as f32;
            peak = peak.max(mono.abs());
            guard.push(mono);
        }
    }
    if peak > 0.0 {
        VOICE_LEVEL.store(peak.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}
