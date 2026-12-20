use super::*;

#[test]
fn md_is_text() {
    assert!(is_text_extension("md"));
    assert!(is_kb_extension("md"));
    assert!(is_image_extension("PNG"));
}

#[test]
fn extracts_wikilinks_with_alias() {
    let links = extract_wikilinks("见 [[Foo|显示名]] 与 [[bar/Baz]] 再 [[Foo]]");
    assert_eq!(links, vec!["Foo", "bar/Baz"]);
    assert_eq!(
        extract_wikilinks("[[Foo#A]] 与 [[#Here]] 再 [[Foo#B]]"),
        vec!["Foo#A", "#Here", "Foo#B"]
    );
}

#[test]
fn resolves_by_stem_and_relative() {
    let files = vec![
        ("C:/vault/notes/Foo.md".into(), "notes/Foo.md".into()),
        ("C:/vault/Bar.md".into(), "Bar.md".into()),
    ];
    assert_eq!(
        resolve_wikilink("Foo", &files),
        Some("C:/vault/notes/Foo.md")
    );
    assert_eq!(
        resolve_wikilink("notes/Foo", &files),
        Some("C:/vault/notes/Foo.md")
    );
    assert_eq!(resolve_wikilink("Bar.md", &files), Some("C:/vault/Bar.md"));
    assert_eq!(
        resolve_wikilink("Foo#Heading", &files),
        Some("C:/vault/notes/Foo.md")
    );
    assert_eq!(split_wikilink_target("#Heading"), ("", Some("Heading")));
    assert_eq!(
        split_wikilink_target("Foo#A section"),
        ("Foo", Some("A section"))
    );
    assert!(resolve_wikilink("missing", &files).is_none());
}

#[test]
fn wikilink_index_matches_linear_resolution() {
    let files = vec![
        (
            "C:/vault/notes/deep/Foo.md".into(),
            "notes/deep/Foo.md".into(),
        ),
        ("C:/vault/notes/Foo.md".into(), "notes/Foo.md".into()),
        ("C:/vault/Bar.md".into(), "Bar.md".into()),
        ("C:/vault/dup/Foo.md".into(), "dup/Foo.md".into()),
    ];
    let index = WikilinkIndex::build(&files);
    for target in [
        "Foo",
        "foo",
        "notes/Foo",
        "notes/Foo.md",
        "Bar",
        "Bar.md",
        "dup/Foo#Heading",
        "missing",
        "",
    ] {
        assert_eq!(
            index.resolve(target),
            resolve_wikilink(target, &files),
            "target={target}"
        );
    }
    // 完整相对路径优先于裸文件名：即使 `Foo` 第一个命中在 `deep/` 下。
    assert_eq!(index.resolve("notes/Foo"), Some("C:/vault/notes/Foo.md"));
    assert!(WikilinkIndex::build(&[]).is_empty());
}

/// 跑法：`cargo test -p wb-domain --lib bench_wikilink -- --ignored --nocapture`
#[test]
#[ignore]
fn bench_wikilink_index_2000_files() {
    let files: Vec<(String, String)> = (0..2000)
        .map(|i| (format!("C:/vault/n{i}.md"), format!("notes/n{i}.md")))
        .collect();
    // 30 个链接：模拟正文里一篇笔记的出链数量。
    let links: Vec<String> = (0..30).map(|i| format!("n{}", i * 37)).collect();

    let started = std::time::Instant::now();
    let linear: Vec<Option<String>> = links
        .iter()
        .map(|link| resolve_wikilink(link, &files).map(str::to_string))
        .collect();
    let linear_cost = started.elapsed();

    let started = std::time::Instant::now();
    let index = WikilinkIndex::build(&files);
    let build_cost = started.elapsed();
    let indexed: Vec<Option<String>> = links
        .iter()
        .map(|link| index.resolve(link).map(str::to_string))
        .collect();
    let indexed_cost = started.elapsed();

    assert_eq!(linear, indexed);
    println!(
        "bench domain/wikilink 2000 files x 30 links: linear={linear_cost:?} index_build={build_cost:?} indexed={indexed_cost:?}"
    );
}

#[test]
fn body_links_to_target() {
    let files = vec![("C:/v/A.md".into(), "A.md".into())];
    assert!(body_links_to("link [[A]] here", "C:/v/A.md", &files));
    assert!(!body_links_to("no link", "C:/v/A.md", &files));
}

#[test]
fn find_spans_respects_word_and_case() {
    let flags = FindFlags {
        whole_word: true,
        match_case: false,
        regex: false,
    };
    let spans = find_spans("Note notes NOTE", "note", flags).unwrap();
    assert_eq!(spans, vec![(0, 4), (11, 15)]);
}
