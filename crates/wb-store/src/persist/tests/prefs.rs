//! 偏好对端合并、主题文件与数据目录。

use super::super::*;
use crate::paths::ensure_data_dir;
use wb_domain::prefs::VoicePrefs;

#[test]
fn prefs_peer_merges_disjoint_fields_and_archives() {
    let dir = tempfile::tempdir().unwrap();
    // 本机改了主题名，对方改了代理：两边都从默认出发，互不冲突。
    let local = AppPrefs {
        theme_name: Some("nord".into()),
        ..Default::default()
    };
    let peer = AppPrefs {
        http_proxy: Some("http://127.0.0.1:7890".into()),
        ..Default::default()
    };
    fs::write(
        dir.path().join(PREFS_PEER_FILE),
        serde_json::to_string(&peer).unwrap(),
    )
    .unwrap();

    let notice = apply_prefs_peer_in(dir.path(), local).expect("合并要给出提示");
    assert!(notice.contains("已合并"), "{notice}");
    // 合并结果写进隔离目录的 prefs.json，两边字段都在。
    let merged: AppPrefs =
        serde_json::from_str(&fs::read_to_string(dir.path().join(PREFS_FILE)).unwrap()).unwrap();
    assert_eq!(merged.theme_name.as_deref(), Some("nord"));
    assert_eq!(merged.http_proxy.as_deref(), Some("http://127.0.0.1:7890"));
    // 源文件改名留档，下次启动不再重复合并。
    assert!(!dir.path().join(PREFS_PEER_FILE).exists());
    assert!(
        fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e
                .file_name()
                .to_string_lossy()
                .starts_with(PREFS_PEER_APPLIED_PREFIX))
    );
}

#[test]
fn prefs_peer_conflict_keeps_local_and_saves_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let local = AppPrefs {
        http_proxy: Some("http://local:1".into()),
        ..Default::default()
    };
    let peer = AppPrefs {
        http_proxy: Some("http://peer:2".into()),
        voice: VoicePrefs {
            enabled: true,
            ..Default::default()
        },
        ..Default::default()
    };
    fs::write(
        dir.path().join(PREFS_PEER_FILE),
        serde_json::to_string(&peer).unwrap(),
    )
    .unwrap();

    let notice = apply_prefs_peer_in(dir.path(), local).expect("合并要给出提示");
    assert!(notice.contains("冲突"), "{notice}");
    let merged: AppPrefs =
        serde_json::from_str(&fs::read_to_string(dir.path().join(PREFS_FILE)).unwrap()).unwrap();
    // 冲突字段保本机；对方单边改的字段照常取进来。
    assert_eq!(merged.http_proxy.as_deref(), Some("http://local:1"));
    assert!(merged.voice.enabled);
    assert!(
        fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e
                .file_name()
                .to_string_lossy()
                .starts_with(PREFS_PEER_CONFLICT_PREFIX))
    );
}

#[test]
fn broken_prefs_peer_is_set_aside_not_merged() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(PREFS_PEER_FILE), "{ not json").unwrap();

    let notice = apply_prefs_peer_in(dir.path(), AppPrefs::default()).expect("坏文件要有提示");
    assert!(notice.contains("不是有效的偏好设置文件"), "{notice}");
    assert!(!dir.path().join(PREFS_PEER_FILE).exists());
    assert!(
        fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e
                .file_name()
                .to_string_lossy()
                .starts_with(PREFS_PEER_BAD_PREFIX))
    );
}

#[test]
fn prefs_default_round_trip_in_memory() {
    let p = AppPrefs::default();
    let json = serde_json::to_string(&p).unwrap();
    let q: AppPrefs = serde_json::from_str(&json).unwrap();
    assert_eq!(p.sidebar_width, q.sidebar_width);
}

#[test]
fn theme_file_parses_mode_and_theme_alias() {
    let a: ThemeFile = serde_json::from_str(r#"{"mode":"dark"}"#).unwrap();
    assert_eq!(
        parse_theme_mode(a.mode.as_deref().unwrap()),
        Some(ThemeModePref::Dark)
    );
    let b: ThemeFile = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
    assert_eq!(
        parse_theme_mode(b.theme.as_deref().unwrap()),
        Some(ThemeModePref::Light)
    );
    assert_eq!(parse_theme_mode("system"), Some(ThemeModePref::System));
}

#[test]
fn data_dir_resolves() {
    let _ = ensure_data_dir();
}
