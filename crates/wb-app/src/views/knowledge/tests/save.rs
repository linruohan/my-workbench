use super::super::preview_sync::{NoteSaveOutcome, save_note_to_disk};
use std::fs;
use wb_host::{read_text, write_text};

fn temp_note(name: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("wb-kb-save-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("note.md");
    write_text(&path, "原稿").unwrap();
    (dir, path.to_string_lossy().into_owned())
}

#[test]
fn unchanged_text_skips_the_write() {
    let (dir, path) = temp_note("unchanged");
    match save_note_to_disk(&path, "原稿", "原稿") {
        NoteSaveOutcome::Unchanged { path: saved } => assert_eq!(saved, path),
        other => panic!("expected unchanged, got {other:?}"),
    }
    assert_eq!(read_text(std::path::Path::new(&path)).unwrap(), "原稿");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn changed_text_replaces_the_note() {
    let (dir, path) = temp_note("changed");
    match save_note_to_disk(&path, "新稿", "原稿") {
        NoteSaveOutcome::Saved { text, .. } => assert_eq!(text, "新稿"),
        other => panic!("expected saved, got {other:?}"),
    }
    assert_eq!(read_text(std::path::Path::new(&path)).unwrap(), "新稿");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn external_edit_writes_a_conflict_copy() {
    let (dir, path) = temp_note("conflict");
    write_text(std::path::Path::new(&path), "别人改过").unwrap();
    match save_note_to_disk(&path, "我的稿", "原稿") {
        NoteSaveOutcome::Conflict {
            original,
            conflict,
            text,
            name,
        } => {
            assert_eq!(original, path);
            assert_eq!(text, "我的稿");
            assert!(name.contains(".conflict-"));
            assert_eq!(
                read_text(std::path::Path::new(&conflict)).unwrap(),
                "我的稿"
            );
        }
        other => panic!("expected conflict, got {other:?}"),
    }
    assert_eq!(read_text(std::path::Path::new(&path)).unwrap(), "别人改过");
    let _ = fs::remove_dir_all(&dir);
}
