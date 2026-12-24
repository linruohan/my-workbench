use super::super::{build_kb_tree, filtered_tree_entries, flatten_kb_tree};

#[test]
fn flatten_tree_follows_expanded_dirs() {
    let entries = vec![
        ("C:/kb/a.md".to_string(), "a.md".to_string(), None),
        ("C:/kb/dir/b.md".to_string(), "dir/b.md".to_string(), None),
        (
            "C:/kb/dir/deep/c.md".to_string(),
            "dir/deep/c.md".to_string(),
            None,
        ),
    ];
    let nodes = build_kb_tree(&entries);
    // 全收起：只有根级两项（a.md 与 dir）。
    let mut rows = Vec::new();
    flatten_kb_tree(&nodes, 0, false, &Default::default(), &mut rows);
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        vec!["dir", "a.md"]
    );
    assert!(rows.iter().all(|r| r.depth == 0));
    assert!(rows[0].is_dir && !rows[0].open);

    // 展开 dir：b.md 进列表，deep 仍收起。
    let mut expanded = std::collections::HashSet::new();
    expanded.insert("dir".to_string());
    let mut rows = Vec::new();
    flatten_kb_tree(&nodes, 0, false, &expanded, &mut rows);
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        vec!["dir", "dir/deep", "dir/b.md", "a.md"]
    );
    assert_eq!(rows[1].depth, 1);
    assert_eq!(rows[2].depth, 1);
    assert!(rows[0].open && !rows[1].open);
    assert!(!rows[2].open && !rows[2].is_dir);

    // 筛选时全展开：三层都摊平，深度逐级 +1。
    let mut rows = Vec::new();
    flatten_kb_tree(&nodes, 0, true, &Default::default(), &mut rows);
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        vec!["dir", "dir/deep", "dir/deep/c.md", "dir/b.md", "a.md"]
    );
    assert_eq!(rows[2].depth, 2);
    assert!(rows.iter().filter(|r| r.is_dir).all(|r| r.open));
}

#[test]
fn nests_files_under_directories() {
    let entries = vec![
        ("/lib/readme.md".into(), "readme.md".into(), None),
        ("/lib/notes/a.md".into(), "notes/a.md".into(), None),
        (
            "/lib/notes/2024/b.md".into(),
            "notes\\2024\\b.md".into(),
            Some("L2 · hello".into()),
        ),
    ];
    let tree = build_kb_tree(&entries);
    assert_eq!(tree.len(), 2);
    assert!(tree[0].file_path.is_none());
    assert_eq!(tree[0].name, "notes");
    assert_eq!(tree[1].name, "readme.md");
    assert_eq!(tree[0].children.len(), 2);
    assert_eq!(tree[0].children[0].name, "2024");
    assert_eq!(tree[0].children[1].name, "a.md");
    assert_eq!(
        tree[0].children[0].children[0].snippet.as_deref(),
        Some("L2 · hello")
    );
}

#[test]
fn filtered_tree_entries_prefers_content_hits() {
    let files = vec![
        ("C:/kb/a.md".into(), "a.md".into()),
        ("C:/kb/notes/b.md".into(), "notes/b.md".into()),
    ];
    let hits = vec![(
        "C:/kb/notes/b.md".into(),
        "notes/b.md".into(),
        Some("L2 · hello".into()),
    )];
    let named = filtered_tree_entries(&files, &[], "", "a", "a", true);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].1, "a.md");
    let content = filtered_tree_entries(&files, &hits, "hello", "hello", "hello", true);
    assert_eq!(content, hits);
}
