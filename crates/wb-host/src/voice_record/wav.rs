//! 16 kHz 单声道 WAV 写入与线性重采样。

use anyhow::{Context, Result};
use std::path::Path;

pub(super) fn write_wav_16k(path: &Path, mono: &[f32], src_rate: u32) -> Result<()> {
    const TARGET: u32 = 16_000;
    let resampled = if src_rate == TARGET {
        mono.to_vec()
    } else {
        resample_linear(mono, src_rate, TARGET)
    };
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: TARGET,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).context("创建 wav 失败")?;
    for &sample in &resampled {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
        writer.write_sample(value)?;
    }
    writer.finalize()?;
    Ok(())
}

pub(super) fn resample_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if input.is_empty() {
        return Vec::new();
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let out_len = ((input.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let i0 = pos.floor() as usize;
        let i1 = (i0 + 1).min(input.len() - 1);
        let t = (pos - i0 as f64) as f32;
        out.push(input[i0] * (1.0 - t) + input[i1] * t);
    }
    out
}
