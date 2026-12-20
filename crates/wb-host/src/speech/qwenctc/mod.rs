//! Qwen3-ASR (encoder + CTC head) inference through `ort`.
//!
//! The pipeline mirrors the reference implementation:
//! 1. Whisper-style log-mel front end (`n_fft` 400, hop 160, 128 mel bins).
//! 2. Fused encoder: `input_features [128, 3000]` + `feature_length [1]`
//!    → `enc_output [390, 2048]`, then trimmed to the valid frame count.
//! 3. CTC head: `enc_output [1, T, 2048]` → `logits [1, T, 72468]`.
//! 4. Greedy collapse (drop repeats, blanks and `<unk>`) and byte-level detokenize.

use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

use super::SpeechStatus;

pub(super) const SAMPLE_RATE: usize = 16_000;
pub(super) const N_FFT: usize = 400;
pub(super) const HOP: usize = 160;
pub(super) const MEL_BINS: usize = 128;
pub(super) const MEL_FRAMES: usize = 3000; // 30 s bucket the encoder was exported for
/// Audio longer than this is split into pieces before inference.
const SEGMENT_SAMPLES: usize = MEL_FRAMES * HOP;
/// Keep a little headroom: the mel front end needs a full analysis window.
const SEGMENT_MARGIN: usize = 1_600; // 0.1 s
/// Frames of mel per `frontend` chunk, used to derive the valid frame count.
pub(super) const CHUNK_MEL_FRAMES: usize = 100;
pub(super) const CHUNK_OUT_FRAMES: usize = 13;
pub(super) const BLANK_ID: usize = 72_466;
pub(super) const UNK_ID: usize = 72_467;
/// 72466 tokens + blank + `<unk>`.
pub(super) const VOCAB: usize = UNK_ID + 1;
/// Frame length used by `split_for_inference`: 20 ms.
const VAD_WINDOW: usize = 320;
/// A window quieter than this fraction of the loudest one counts as silence.
const VAD_RELATIVE_FLOOR: f32 = 0.02;

/// Preload the encoder, CTC head and vocabulary.
pub(super) fn warm(dir: &Path) -> Result<()> {
    engine::with_engine(dir, |_| Ok(()))
}

/// Release the loaded engine (e.g. after its files were deleted or replaced).
pub(super) fn unload() {
    engine::unload();
}

pub(super) fn transcribe(status: &SpeechStatus, wav: &Path) -> Result<String> {
    if !status.ready {
        bail!(
            "QwenCTC 模型未就绪（缺少 {}）。请在设置 → 语音输入中下载。",
            if status.missing.is_empty() {
                "模型文件".to_string()
            } else {
                status.missing.join("、")
            }
        );
    }
    let dir = PathBuf::from(&status.model_dir);
    let samples = read_wav_16k(wav)?;
    if samples.is_empty() {
        bail!("录音为空");
    }

    // The encoder only accepts a 30 s bucket, so longer audio is cut at
    // pauses beforehand. Segments run back to back on the same engine.
    let segments = split_for_inference(&samples);
    let text = engine::with_engine(&dir, |engine| {
        let mut pieces = Vec::with_capacity(segments.len());
        for (start, end) in segments {
            let piece = engine::transcribe_segment(engine, &samples[start..end])?;
            let piece = piece.trim();
            if piece.is_empty() {
                continue;
            }
            pieces.push(piece.to_string());
        }
        Ok(pieces.join("，"))
    })?;
    let text = text.trim().to_string();
    if text.is_empty() {
        bail!("未识别到语音内容");
    }
    Ok(text)
}

/// Byte ranges of `samples` that each fit the encoder's 30 s bucket.
///
/// Audio within the limit is returned whole. Longer audio is cut as close to
/// the bucket boundary as possible, preferring a nearby quiet window so a
/// word is less likely to be sliced in half.
fn split_for_inference(samples: &[f32]) -> Vec<(usize, usize)> {
    let limit = SEGMENT_SAMPLES - SEGMENT_MARGIN;
    if samples.len() <= limit {
        return vec![(0, samples.len())];
    }

    // Energy per 20 ms window, used to look for pauses near each cut.
    let windows = samples.len().div_ceil(VAD_WINDOW);
    let mut energy = Vec::with_capacity(windows);
    let mut peak = 0f32;
    for window in 0..windows {
        let start = window * VAD_WINDOW;
        let end = (start + VAD_WINDOW).min(samples.len());
        let slice = &samples[start..end];
        if slice.is_empty() {
            energy.push(0.0);
            continue;
        }
        let mean =
            slice.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>() / slice.len() as f64;
        let level = mean.sqrt() as f32;
        peak = peak.max(level);
        energy.push(level);
    }
    let floor = peak * VAD_RELATIVE_FLOOR;

    let mut segments = Vec::new();
    let mut cursor = 0usize;
    while samples.len().saturating_sub(cursor) > limit {
        let hard_cut = cursor + limit;
        // Search the last quarter of the segment for the quietest window.
        let search_from = cursor + limit * 3 / 4;
        let from_window = search_from / VAD_WINDOW;
        let to_window = (hard_cut / VAD_WINDOW).min(energy.len().saturating_sub(1));
        let mut best = None::<(f32, usize)>;
        for window in from_window..=to_window {
            let level = energy.get(window).copied().unwrap_or(0.0);
            if level <= floor && best.is_none_or(|(best_level, _)| level < best_level) {
                best = Some((level, window));
            }
        }
        // Prefer the middle of the pause, not its first silent window.
        let cut = match best {
            Some((_, window)) => {
                let mut end_window = window;
                while end_window < to_window
                    && energy
                        .get(end_window + 1)
                        .is_some_and(|level| *level <= floor)
                {
                    end_window += 1;
                }
                ((window + end_window).div_ceil(2) + 1) * VAD_WINDOW
            }
            // No pause found: cut at the hard limit.
            None => hard_cut,
        }
        .min(hard_cut)
        .min(samples.len());
        if cut <= cursor {
            break;
        }
        segments.push((cursor, cut));
        cursor = cut;
    }
    if cursor < samples.len() {
        segments.push((cursor, samples.len()));
    }
    segments
}

/// Encoder output frames for a given mel length: 13 fps, not 50 fps.
pub(super) fn valid_frames(mel_len: usize) -> usize {
    let full = mel_len / CHUNK_MEL_FRAMES;
    let leave = mel_len % CHUNK_MEL_FRAMES;
    full * CHUNK_OUT_FRAMES + if leave == 0 { 0 } else { (leave - 1) / 8 + 1 }
}

mod engine;
mod mel;
mod wav;

pub(in crate::speech) use mel::log_mel;
pub(in crate::speech) use wav::read_wav_16k;

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// Same synthetic signal as the numpy reference below.
    fn test_signal() -> Vec<f32> {
        (0..16_000)
            .map(|i| {
                let t = i as f64 / 16_000.0;
                if i < 8_000 {
                    (0.5 * (2.0 * PI * 440.0 * t).sin()) as f32
                } else {
                    0.1
                }
            })
            .collect()
    }

    #[test]
    fn mel_matches_transformers_reference() {
        let mel = log_mel(&test_signal());
        assert_eq!(mel.len(), MEL_BINS * 100);
        // Values from `transformers.WhisperFeatureExtractor` on the same signal.
        let expected_first = [
            0.90752f32, 1.005084, 0.986405, 0.95195, 1.042523, 0.929623, 1.05076, 1.006051,
        ];
        for (bin, want) in expected_first.iter().enumerate() {
            let got = mel[bin * 100];
            assert!(
                (got - want).abs() < 5e-4,
                "mel bin {bin} frame 0：{got} 应为 {want}"
            );
        }
        let expected_mid = [0.936421f32, 1.033985, 0.954717, 0.920262];
        for (bin, want) in expected_mid.iter().enumerate() {
            let got = mel[bin * 100 + 50];
            assert!(
                (got - want).abs() < 5e-4,
                "mel bin {bin} frame 50：{got} 应为 {want}"
            );
        }
    }

    #[test]
    fn valid_frames_follows_13fps_buckets() {
        assert_eq!(valid_frames(180), 23);
        assert_eq!(valid_frames(100), 13);
        assert_eq!(valid_frames(3000), 390);
        assert_eq!(valid_frames(0), 0);
    }

    /// Everything the splitter returns must fit in one encoder bucket.
    #[test]
    fn split_keeps_segments_within_the_bucket() {
        let limit = SEGMENT_SAMPLES - SEGMENT_MARGIN;
        for seconds in [1usize, 29, 30, 31, 60, 95, 200] {
            let samples = vec![0.2f32; SAMPLE_RATE * seconds];
            let segments = split_for_inference(&samples);
            assert!(!segments.is_empty(), "{seconds}s produced no segments");
            let mut expected_start = 0;
            for (start, end) in &segments {
                assert_eq!(*start, expected_start, "segments must be contiguous");
                assert!(end > start, "empty segment at {seconds}s");
                assert!(
                    end - start <= limit,
                    "segment {} samples exceeds {limit} at {seconds}s",
                    end - start
                );
                expected_start = *end;
            }
            assert_eq!(
                expected_start,
                samples.len(),
                "segments must cover the whole recording at {seconds}s"
            );
        }
    }

    /// Short audio must be a single segment so no text is split needlessly.
    #[test]
    fn short_audio_is_one_segment() {
        let samples = vec![0.1f32; SAMPLE_RATE * 5];
        assert_eq!(split_for_inference(&samples), vec![(0, samples.len())]);
    }

    /// Cuts should land in silence rather than through speech.
    #[test]
    fn split_prefers_a_pause() {
        // 45 s of tone with a clear quiet stretch around 22-24 s.
        let mut samples = vec![0.3f32; SAMPLE_RATE * 45];
        let quiet_start = SAMPLE_RATE * 22;
        let quiet_end = SAMPLE_RATE * 24;
        samples[quiet_start..quiet_end].fill(0.0);

        let segments = split_for_inference(&samples);
        assert_eq!(segments.len(), 2);
        let cut = segments[0].1;
        assert!(
            cut >= quiet_start && cut <= quiet_end,
            "cut at {cut} should fall inside the pause {quiet_start}..{quiet_end}"
        );
    }

    #[test]
    fn collapse_drops_repeats_blank_and_unk() {
        let mut logits = vec![0f32; VOCAB * 6];
        // frame 0 → 5, frame 1 → 5 (repeat), frame 2 → blank,
        // frame 3 → 7, frame 4 → unk, frame 5 → 9
        for (frame, id) in [
            (0usize, 5usize),
            (1, 5),
            (2, BLANK_ID),
            (3, 7),
            (4, UNK_ID),
            (5, 9),
        ] {
            logits[frame * VOCAB + id] = 1.0;
        }
        assert_eq!(engine::collapse(&logits), vec![5, 7, 9]);
    }
}
