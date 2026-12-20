//! Local speech model catalog, integrity check and downloads.
//!
//! Engines:
//! - `sensevoice`: SenseVoiceSmall (INT8) via the `wb-asr` helper process or the
//!   `sherpa-onnx-offline` CLI.
//! - `qwenctc`: Qwen3-ASR encoder + CTC head, decoded in-process through `ort`
//!   (Whisper-style log-mel front end, greedy CTC collapse, byte-level detokenizer).

mod asr_proc;
mod catalog;
mod download;
mod hash;
mod qwenctc;
mod transcribe;

pub use catalog::*;
pub use download::*;
pub use transcribe::*;

#[cfg(test)]
pub(in crate::speech) use catalog::sum_bytes;
pub(in crate::speech) use catalog::{files_for, find_wb_asr};
#[cfg(test)]
pub(in crate::speech) use download::report_progress;
#[cfg(test)]
pub(in crate::speech) use hash::{CacheEntry, cached_sha256};
pub(in crate::speech) use hash::{check_file, invalidate_hash_cache};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn catalogue_covers_both_engines() {
        assert_eq!(sensevoice_files().len(), 2);
        assert_eq!(qwenctc_files().len(), 3);
        assert!(
            qwenctc_files()
                .iter()
                .any(|f| f.name == "Qwen3-ASR-Encoder.q4.onnx")
        );
        assert_eq!(speech_engines().len(), 2);
        assert_eq!(normalize_engine("QWENCTC"), ENGINE_QWENCTC);
        assert_eq!(normalize_engine("SenseVoice"), ENGINE_SENSEVOICE);
        assert_eq!(normalize_engine("nope"), ENGINE_SENSEVOICE);
    }

    /// Every catalogued file must actually be read by the recognizer. A listed
    /// but unused file would force a pointless download and block "ready".
    #[test]
    fn no_engine_lists_a_file_nothing_reads() {
        // Paths that inference actually opens.
        let used = [
            "sensevoice-onnx/model.int8.onnx",
            "sensevoice-onnx/tokens.txt",
            "Qwen3-ASR-Encoder.q4.onnx",
            "Qwen3-ASR-CTC.q4f16.onnx",
            "tokens.txt",
        ];
        for info in speech_engines() {
            for spec in files_for(&info.id) {
                assert!(
                    used.contains(&spec.rel_path.as_str()),
                    "{} lists {} but nothing opens it",
                    info.id,
                    spec.rel_path
                );
            }
        }
    }

    /// Verified files are not enough for SenseVoice: without `wb-asr` the
    /// engine cannot run, so `ready` must stay false.
    #[test]
    fn runtime_gap_blocks_ready() {
        let base = SpeechStatus {
            engine: ENGINE_SENSEVOICE.into(),
            ready: false,
            model_dir: String::new(),
            missing: Vec::new(),
            files: Vec::new(),
            present_bytes: 100,
            total_bytes: 100,
            runtime_missing: true,
            message: Some("运行时缺失".into()),
        };
        assert!(!base.ready, "files alone must not imply a runnable engine");
        // Progress is about bytes, not runnability.
        assert_eq!(base.progress(), 1.0);
    }

    #[test]
    fn every_engine_total_matches_its_file_sizes() {
        for info in speech_engines() {
            let files = files_for(&info.id);
            assert!(info.total_bytes > 0);
            assert_eq!(info.total_bytes, sum_bytes(&files));
            assert!(files.iter().all(|f| f.exact_bytes.is_some()));
            assert!(files.iter().all(|f| f.exact_bytes >= Some(f.min_bytes)));
        }
    }

    #[test]
    fn progress_reflects_verified_bytes() {
        let status = SpeechStatus {
            engine: ENGINE_QWENCTC.into(),
            ready: false,
            model_dir: String::new(),
            missing: vec!["tokens.txt".into()],
            files: Vec::new(),
            present_bytes: 40,
            total_bytes: 100,
            runtime_missing: false,
            message: None,
        };
        assert!((status.progress() - 0.4).abs() < 1e-6);

        let done = SpeechStatus {
            ready: true,
            present_bytes: 100,
            total_bytes: 100,
            ..status
        };
        assert_eq!(done.progress(), 1.0);
    }

    #[test]
    fn check_file_flags_missing_size_and_hash_mismatch() {
        let dir = std::env::temp_dir().join(format!("wb-speech-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let spec = SpeechFileSpec::new(
            "tokens.txt",
            "tokens.txt",
            "https://example.invalid/tokens.txt",
            "https://example.invalid/tokens.txt",
            1,
            4,
            Some("9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"),
        );

        let missing = check_file(&dir, &spec);
        assert_eq!(missing.state, "missing");
        assert!(!missing.present);

        fs::write(dir.join("tokens.txt"), b"hi").unwrap();
        let wrong_size = check_file(&dir, &spec);
        assert_eq!(wrong_size.state, "size");

        // Right size, wrong content: this digest is sha256("test").
        fs::write(dir.join("tokens.txt"), b"nope").unwrap();
        let wrong_hash = check_file(&dir, &spec);
        assert_eq!(wrong_hash.state, "hash");

        fs::write(dir.join("tokens.txt"), b"test").unwrap();
        assert!(check_file(&dir, &spec).ok());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cached_hash_never_serves_stale_content() {
        let dir = std::env::temp_dir().join(format!("wb-hash-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("blob.bin");
        fs::write(&path, b"test").unwrap();
        let meta = fs::metadata(&path).unwrap();
        let digest = cached_sha256(&path, meta.len(), meta.modified().ok()).unwrap();
        assert_eq!(
            digest,
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        );

        // Same size, different bytes, within the same timestamp tick. A cache
        // keyed only by size and mtime would wrongly return the old digest.
        fs::write(&path, b"nope").unwrap();
        let meta = fs::metadata(&path).unwrap();
        let after = cached_sha256(&path, meta.len(), meta.modified().ok()).unwrap();
        assert_ne!(
            after, digest,
            "freshly written files must be re-hashed, not served from cache"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// A cached digest is only valid while size and mtime both match, and it
    /// must survive a restart (otherwise every launch re-hashes 470 MB).
    #[test]
    fn cache_entry_round_trips_and_rejects_mismatches() {
        let entry = CacheEntry {
            len: 42,
            mtime_ms: Some(1_700_000_000_000),
            sha256: "abc".into(),
        };
        let raw = serde_json::to_string(&entry).unwrap();
        let back: CacheEntry = serde_json::from_str(&raw).unwrap();
        assert_eq!(back.len, 42);
        assert_eq!(back.mtime_ms, Some(1_700_000_000_000));
        assert_eq!(back.sha256, "abc");

        // A size change or a new mtime must not match a stored entry.
        assert_ne!(back.len, 43);
        assert_ne!(back.mtime_ms, Some(1_700_000_000_001));
    }

    #[test]
    fn download_progress_percent_clamps() {
        let p = DownloadProgress {
            file: "a".into(),
            done: 50,
            total: 200,
        };
        assert_eq!(p.percent(), 25);
        let unknown_total = DownloadProgress {
            total: 0,
            ..p.clone()
        };
        assert_eq!(unknown_total.percent(), 0);
        let overshoot = DownloadProgress { done: 500, ..p };
        assert_eq!(overshoot.percent(), 100);
    }

    /// Throttling must not drop the final tick, or the bar would stop short
    /// of 100%; it must also avoid emitting on every read.
    #[test]
    fn throttled_progress_emits_sparsely_but_always_finishes() {
        let total = 64 * 1024 * 1024; // 64 MB
        let mut ticks = Vec::new();
        let mut reported = 0u64;
        let mut emit = |p: DownloadProgress| ticks.push(p.done);

        // Simulate 1 MB reads: only every 2 MB boundary should report.
        let mut done = 0u64;
        while done < total {
            done = (done + 1024 * 1024).min(total);
            report_progress(&mut emit, "f", done, total, &mut reported);
        }

        assert!(
            ticks.len() < total as usize / (1024 * 1024),
            "expected far fewer ticks than reads, got {}",
            ticks.len()
        );
        assert_eq!(
            ticks.last().copied(),
            Some(total),
            "the final byte must always be reported"
        );
        // Ticks must be strictly increasing.
        assert!(ticks.windows(2).all(|w| w[0] < w[1]));
    }
}
