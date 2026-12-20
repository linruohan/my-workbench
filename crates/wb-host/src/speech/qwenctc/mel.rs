//! Whisper 风格对数梅尔前端。

use super::{HOP, MEL_BINS, N_FFT, SAMPLE_RATE};
use rustfft::FftPlanner;
use rustfft::num_complex::Complex;
use std::f64::consts::PI;
use std::sync::OnceLock;

pub(super) fn hz_to_mel(hz: f64) -> f64 {
    const MIN_LOG_HZ: f64 = 1000.0;
    const MIN_LOG_MEL: f64 = 15.0;
    if hz < MIN_LOG_HZ {
        3.0 * hz / 200.0
    } else {
        MIN_LOG_MEL + (hz / MIN_LOG_HZ).ln() * (27.0 / 6.4f64.ln())
    }
}

pub(super) fn mel_to_hz(mel: f64) -> f64 {
    const MIN_LOG_HZ: f64 = 1000.0;
    const MIN_LOG_MEL: f64 = 15.0;
    if mel < MIN_LOG_MEL {
        200.0 * mel / 3.0
    } else {
        MIN_LOG_HZ * ((6.4f64.ln() / 27.0) * (mel - MIN_LOG_MEL)).exp()
    }
}

/// Slaney-normalized, Slaney-scaled triangular bank: `[MEL_BINS][N_FFT/2 + 1]`.
pub(super) fn mel_filter_bank() -> Vec<f32> {
    static BANK: OnceLock<Vec<f32>> = OnceLock::new();
    BANK.get_or_init(|| {
        let bins = N_FFT / 2 + 1;
        let mel_min = hz_to_mel(0.0);
        let mel_max = hz_to_mel(8000.0);
        let mut filter_hz = Vec::with_capacity(MEL_BINS + 2);
        for i in 0..MEL_BINS + 2 {
            let t = mel_min + (mel_max - mel_min) * i as f64 / (MEL_BINS + 1) as f64;
            filter_hz.push(mel_to_hz(t));
        }
        let fft_hz: Vec<f64> = (0..bins)
            .map(|i| (SAMPLE_RATE as f64 / 2.0) * i as f64 / (bins - 1) as f64)
            .collect();

        let mut bank = vec![0f32; MEL_BINS * bins];
        for m in 0..MEL_BINS {
            let left = filter_hz[m];
            let center = filter_hz[m + 1];
            let right = filter_hz[m + 2];
            let enorm = 2.0 / (right - left);
            for (b, &hz) in fft_hz.iter().enumerate() {
                let down = (hz - left) / (center - left);
                let up = (right - hz) / (right - center);
                let weight = down.min(up).max(0.0);
                bank[m * bins + b] = (weight * enorm) as f32;
            }
        }
        bank
    })
    .clone()
}

/// Periodic Hann window of `N_FFT` samples (same as `np.hanning(N_FFT + 1)[:-1]`).
pub(super) fn hann_window() -> &'static [f64] {
    static WINDOW: OnceLock<Vec<f64>> = OnceLock::new();
    WINDOW.get_or_init(|| {
        (0..N_FFT)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f64 / N_FFT as f64).cos())
            .collect()
    })
}

pub(super) fn reflect_pad(samples: &[f32], pad: usize) -> Vec<f64> {
    let len = samples.len();
    let mut out = vec![0f64; len + pad * 2];
    for (i, slot) in out.iter_mut().enumerate().take(pad) {
        // Mirror without repeating the edge sample, like `np.pad(mode="reflect")`.
        let src = (pad - i).min(len.saturating_sub(1));
        *slot = samples[src] as f64;
    }
    for (i, &s) in samples.iter().enumerate() {
        out[pad + i] = s as f64;
    }
    for i in 0..pad {
        let src = len.saturating_sub(2 + i);
        out[pad + len + i] = samples[src] as f64;
    }
    out
}

/// Whisper log-mel spectrogram, returned as `[MEL_BINS][frames]` (bin-major).
pub(in crate::speech) fn log_mel(samples: &[f32]) -> Vec<f32> {
    if samples.len() < N_FFT {
        return Vec::new();
    }
    let pad = N_FFT / 2;
    let padded = reflect_pad(samples, pad);
    let frames = 1 + (padded.len() - N_FFT) / HOP;
    // The reference drops the trailing frame to keep `len / hop` frames.
    let frames = frames.saturating_sub(1);
    if frames == 0 {
        return Vec::new();
    }

    let window = hann_window();
    let bank = mel_filter_bank();
    let bins = N_FFT / 2 + 1;
    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(N_FFT);

    let mut out = vec![0f32; MEL_BINS * frames];
    let mut buffer = vec![Complex::new(0f64, 0f64); N_FFT];
    let mut power = vec![0f64; bins];

    for frame in 0..frames {
        let start = frame * HOP;
        for (i, slot) in buffer.iter_mut().enumerate() {
            *slot = Complex::new(padded[start + i] * window[i], 0.0);
        }
        fft.process(&mut buffer);
        for (i, slot) in power.iter_mut().enumerate() {
            let c = buffer[i];
            *slot = c.re * c.re + c.im * c.im;
        }
        for m in 0..MEL_BINS {
            let row = &bank[m * bins..(m + 1) * bins];
            let mut acc = 0f64;
            for (w, p) in row.iter().zip(power.iter()) {
                acc += *w as f64 * *p;
            }
            out[m * frames + frame] = (acc.max(1e-10)).log10() as f32;
        }
    }

    // Clamp every frame to 8 orders of magnitude below the global peak, then
    // map to the normalized range the encoder was trained on.
    let mut peak = f32::NEG_INFINITY;
    for v in &out {
        peak = peak.max(*v);
    }
    let floor = peak - 8.0;
    for v in out.iter_mut() {
        *v = ((*v).max(floor) + 4.0) / 4.0;
    }
    out
}
