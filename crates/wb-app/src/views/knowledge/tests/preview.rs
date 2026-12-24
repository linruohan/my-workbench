use super::super::{
    KbMode, apply_preview_task_toggle, file_uri_to_path, highlights_for_preview, kb_heading_accent,
    kb_heading_accents, kb_heading_size, markdown_heading_range, markdown_scroll_outline,
    parse_wiki_href, preview_markdown_in, resolve_preview_image_path, scan_backlinks,
    wikilinks_for_preview_in,
};
use gpui_kit::px;
use std::path::PathBuf;
use wb_domain::WikilinkIndex;

#[test]
fn kb_mode_round_trips_and_cycles() {
    for mode in [KbMode::Live, KbMode::Source, KbMode::Preview] {
        assert_eq!(KbMode::from_pref(mode.as_str()), mode);
    }
    // 历史值缺失或写坏时回到分栏，和旧版本行为一致。
    assert_eq!(KbMode::from_pref(""), KbMode::Live);
    assert_eq!(KbMode::from_pref(" PREVIEW "), KbMode::Preview);
    // `fuse` / `edit` 是已取消的「就地编辑」，当作未知值回落到分栏。
    assert_eq!(KbMode::from_pref("fuse"), KbMode::Live);
    assert_eq!(KbMode::from_pref("edit"), KbMode::Live);
    // Ctrl+E 在三态之间循环，一个都不会被跳过。
    assert_eq!(KbMode::Live.next(), KbMode::Source);
    assert_eq!(KbMode::Source.next(), KbMode::Preview);
    assert_eq!(KbMode::Preview.next(), KbMode::Live);
}

#[test]
fn outline_reverse_lookup_matches_forward() {
    let outline = markdown_scroll_outline(
        "# A
text

## B
more
",
    );
    for line in [0.0f32, 1.0, 2.0] {
        let item = outline.item_for_line(line);
        let back = outline.line_for_item(item);
        // 锚点之间线性插值，映射回去应落在同一行附近。
        assert!(
            (back - line).abs() < 1.5,
            "line {line} -> item {item} -> {back}"
        );
    }
}

#[test]
fn wikilinks_become_preview_links() {
    let md = "见 [[note]] 与 [[other|其它]]。";
    assert_eq!(
        wikilinks_for_preview_in(md, &[]),
        "见 [note](wiki:///note) 与 [其它](wiki:///other)。"
    );
    assert_eq!(
        wikilinks_for_preview_in("[[note#A section]] 与 [[#Here]] 与 [[a b]]", &[]),
        "[note#A section](wiki:///note#A%20section) 与 [#Here](wiki:///#Here) 与 [a b](wiki:///a%20b)"
    );
    assert_eq!(
        parse_wiki_href("wiki:///note#A%20section"),
        Some(("note".into(), Some("A section".into())))
    );
    assert_eq!(
        parse_wiki_href("wiki:///#Here"),
        Some(("".into(), Some("Here".into())))
    );
}

#[test]
fn preview_heading_range_matches_fragment() {
    let md = "# Intro\n\npara\n\n## A section\n";
    let range = markdown_heading_range(md, "A section").unwrap();
    assert_eq!(&md[range.clone()], "## A section");
    assert_eq!(
        markdown_heading_range(md, "a-section").map(|r| &md[r]),
        Some("## A section")
    );
    assert!(markdown_heading_range(md, "missing").is_none());
}

#[test]
fn image_wikilinks_become_markdown_images() {
    assert_eq!(
        wikilinks_for_preview_in("见 ![[photo.png]] 与 [[note]]。", &[]),
        "见 ![photo.png](photo.png) 与 [note](wiki:///note)。"
    );
    assert_eq!(
        wikilinks_for_preview_in("![[assets/a.jpg|图]]", &[]),
        "![图](assets/a.jpg)"
    );
    assert_eq!(
        wikilinks_for_preview_in("![[my photo.png]]", &[]),
        "![my photo.png](<my photo.png>)"
    );
    assert_eq!(
        wikilinks_for_preview_in("见 ![[note]]。", &[]),
        "见 [note](wiki:///note)。"
    );
}

#[test]
fn note_embeds_quote_an_excerpt() {
    let tmp = std::env::temp_dir().join(format!("wb-kb-embed-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("note.md");
    std::fs::write(
        &path,
        "---\ntitle: x\n---\n# Hello\n\nfirst para\n\n- [ ] task\n",
    )
    .unwrap();
    let files = vec![(path.to_string_lossy().into(), "note.md".into())];
    let preview = preview_markdown_in("见 ![[note]]", &files);
    assert!(preview.contains("[note](wiki:///note)"));
    assert!(preview.contains("first para"));
    assert!(preview.contains("- task"));
    assert!(!preview.contains("[ ]"));
    assert!(!preview.contains("title: x"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn relative_image_prefers_note_dir() {
    let tmp = std::env::temp_dir().join(format!("wb-kb-img-{}", std::process::id()));
    let note_dir = tmp.join("notes");
    let root = tmp.clone();
    std::fs::create_dir_all(&note_dir).unwrap();
    std::fs::write(note_dir.join("a.png"), b"note").unwrap();
    std::fs::write(root.join("a.png"), b"root").unwrap();
    let path = resolve_preview_image_path("a.png", Some(&note_dir), Some(&root), &[]).unwrap();
    assert_eq!(path, note_dir.join("a.png"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn relative_image_falls_back_to_library_root() {
    let tmp = std::env::temp_dir().join(format!("wb-kb-img-root-{}", std::process::id()));
    let note_dir = tmp.join("notes");
    std::fs::create_dir_all(tmp.join("assets")).unwrap();
    std::fs::create_dir_all(&note_dir).unwrap();
    std::fs::write(tmp.join("assets").join("pic.png"), b"root").unwrap();
    let path =
        resolve_preview_image_path("assets/pic.png", Some(&note_dir), Some(&tmp), &[]).unwrap();
    assert_eq!(path, tmp.join("assets").join("pic.png"));
    let vault =
        resolve_preview_image_path("/assets/pic.png", Some(&note_dir), Some(&tmp), &[]).unwrap();
    assert_eq!(vault, tmp.join("assets").join("pic.png"));
    let parent = tmp.join("assets").join("pic.png");
    let nested = note_dir.join("sub");
    std::fs::create_dir_all(&nested).unwrap();
    let via_parent =
        resolve_preview_image_path("../../assets/pic.png", Some(&nested), Some(&tmp), &[]).unwrap();
    assert_eq!(via_parent, parent);
    let listed = resolve_preview_image_path(
        "pic.png",
        Some(&note_dir),
        Some(&tmp),
        &[(
            parent.to_string_lossy().into_owned(),
            "assets/pic.png".into(),
        )],
    )
    .unwrap();
    assert_eq!(listed, parent);
    let spaced = note_dir.join("my photo.png");
    std::fs::write(&spaced, b"sp").unwrap();
    let via_space =
        resolve_preview_image_path("my%20photo.png", Some(&note_dir), Some(&tmp), &[]).unwrap();
    assert_eq!(via_space, spaced);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn listed_image_prefers_note_dir_without_disk_probe() {
    let note_dir = PathBuf::from(r"D:\kb\notes");
    let root = PathBuf::from(r"D:\kb");
    let note_image = note_dir.join("a.png");
    let root_image = root.join("a.png");
    let files = [
        (
            note_image.to_string_lossy().into_owned(),
            "notes/a.png".into(),
        ),
        (root_image.to_string_lossy().into_owned(), "a.png".into()),
    ];
    let path = resolve_preview_image_path("a.png", Some(&note_dir), Some(&root), &files).unwrap();
    assert_eq!(path, note_image);
}

#[test]
fn listed_library_skips_disk_fallback_for_missing_image() {
    let tmp = std::env::temp_dir().join(format!("wb-kb-img-listed-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("missing.png"), b"disk").unwrap();
    let files = [(
        tmp.join("other.png").to_string_lossy().into_owned(),
        "other.png".into(),
    )];
    assert!(
        resolve_preview_image_path("missing.png", Some(&tmp), Some(&tmp), &files).is_none(),
        "列表就绪后即使磁盘上有同名文件也不再探盘"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn file_uri_decodes_windows_path() {
    let path = file_uri_to_path("file:///C:/kb/a%20b.png").unwrap();
    assert_eq!(path, PathBuf::from(r"C:/kb/a b.png"));
}

#[test]
fn live_outline_maps_headings_to_blocks() {
    let md = "# A\n\npara\n\n## B\n";
    let outline = markdown_scroll_outline(md);
    assert!((outline.item_for_line(0.0) - 0.0).abs() < 0.01);
    assert!((outline.item_for_line(4.0) - 2.0).abs() < 0.01);
    let mid = outline.item_for_line(2.0);
    assert!(mid > 0.4 && mid < 1.6);
    assert!((outline.line_for_item(2.0) - 4.0).abs() < 0.01);
}

#[test]
fn heading_accents_follow_theme() {
    let theme = gpui_kit::component::Theme::default();
    let accents = kb_heading_accents(&theme);
    assert_eq!(kb_heading_accent(1, &accents), theme.primary);
    assert_eq!(kb_heading_accent(2, &accents), theme.magenta);
    assert_eq!(kb_heading_accent(3, &accents), theme.yellow);
    assert_eq!(kb_heading_accent(4, &accents), theme.green);
    assert_eq!(kb_heading_accent(5, &accents), theme.cyan);
    assert_eq!(kb_heading_accent(6, &accents), theme.blue);
    // 越界级别收敛到最后一档，不会 panic。
    assert_eq!(kb_heading_accent(9, &accents), theme.blue);
    assert_eq!(kb_heading_size(1, px(16.)), px(32.));
    assert_eq!(kb_heading_size(2, px(16.)), px(25.6));
    assert_eq!(kb_heading_size(3, px(16.)), px(20.8));
    assert_eq!(kb_heading_size(4, px(16.)), px(17.92));
    assert_eq!(kb_heading_size(5, px(16.)), px(16.));
    assert_eq!(kb_heading_size(6, px(16.)), px(14.08));
    let sizes: Vec<_> = (1..=6)
        .map(|level| kb_heading_size(level, px(16.)))
        .collect();
    assert!(sizes.windows(2).all(|pair| pair[0] > pair[1]));
}

#[test]
fn highlights_become_mark_tags() {
    assert_eq!(
        highlights_for_preview("见 ==重点== 即可。"),
        "见 <mark>重点</mark> 即可。"
    );
    assert_eq!(highlights_for_preview("`==raw==`"), "`==raw==`");
    assert_eq!(
        highlights_for_preview("```\n==code==\n```"),
        "```\n==code==\n```"
    );
    assert_eq!(
        preview_markdown_in("[[n]] 与 ==x==", &[]),
        "[n](wiki:///n) 与 <mark>x</mark>"
    );
}

#[test]
fn toggling_a_task_maps_through_wikilinks() {
    let source = "见 [[note]]\n- [ ] 待办\n";
    let preview = preview_markdown_in(source, &[]);
    let marker = preview.find("[ ]").map(|i| i..i + 3).unwrap();
    let next = apply_preview_task_toggle(source, &preview, marker, true).unwrap();
    assert_eq!(next, "见 [[note]]\n- [x] 待办\n");
}

#[test]
fn scan_backlinks_reuses_the_built_index() {
    let dir = std::env::temp_dir().join(format!(
        "wb-backlink-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("target.md");
    let linker = dir.join("linker.md");
    let other = dir.join("other.md");
    std::fs::write(&target, "目标笔记\n").unwrap();
    std::fs::write(&linker, "见 [[target]]\n").unwrap();
    std::fs::write(&other, "没有双链\n").unwrap();
    let files = vec![
        (
            target.to_string_lossy().to_string(),
            "target.md".to_string(),
        ),
        (
            linker.to_string_lossy().to_string(),
            "linker.md".to_string(),
        ),
        (other.to_string_lossy().to_string(), "other.md".to_string()),
    ];
    let index = WikilinkIndex::build(&files);
    let hits = scan_backlinks(&target.to_string_lossy(), &files, &index);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        hits,
        vec![(
            linker.to_string_lossy().to_string(),
            "linker.md".to_string()
        )]
    );
}
