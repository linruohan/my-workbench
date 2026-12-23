use super::*;
use std::collections::HashMap;
use std::process::Command;

#[test]
fn capped_listing_reports_truncation_only_when_a_file_is_left_out() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-cap-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).unwrap();
    for name in ["a.md", "b.md", "c.md"] {
        fs::write(dir.join(name), "x").unwrap();
    }
    // 目录 / 非 md 文件不算在截断里：上限 3 刚好列完 3 篇。
    fs::write(dir.join("ignored.bin"), "x").unwrap();
    let (all, truncated) = list_files_recursive_capped(&dir, 3).unwrap();
    assert_eq!(all.len(), 3);
    assert!(!truncated, "只有目录和非 md 文件剩下，不算截断");

    let (two, truncated) = list_files_recursive_capped(&dir, 2).unwrap();
    assert_eq!(two.len(), 2);
    assert!(truncated, "还剩一篇 md 没列出来");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn finds_body_and_skips_when_empty_query() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-search-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.md"), "# Hello\nfindme unique-token\n").unwrap();
    fs::write(dir.join("b.md"), "nothing here\n").unwrap();
    assert!(search_kb_content(&dir, "  ", 50, 10).unwrap().is_empty());
    let hits = search_kb_content(&dir, "unique-token", 50, 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].relative, "a.md");
    assert_eq!(hits[0].line, 2);
    fs::write(dir.join("unique-token.md"), "no match in body\n").unwrap();
    let named = search_kb_content(&dir, "unique-token", 50, 10).unwrap();
    assert!(
        named
            .iter()
            .any(|h| h.relative == "unique-token.md" && h.line == 0)
    );
    assert!(named.iter().any(|h| h.relative == "a.md" && h.line == 2));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ascii_query_matches_inside_cjk_lines() {
    // 中文正文里夹着英文：ASCII 查询按字节比较，不能因为「整行不是 ASCII」
    // 就退回逐行小写化；片段仍然要取原文那行。
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-mixed-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("会议.md"),
        "# 会议
第二行 写的是 Weekly Review 结论
第三行无关
",
    )
    .unwrap();
    let hits = search_kb_content(&dir, "weekly", 50, 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, 2);
    assert!(hits[0].snippet.contains("Weekly Review"));
    // 查询全大写同样命中。
    assert_eq!(search_kb_content(&dir, "WEEKLY", 50, 10).unwrap().len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cjk_query_returns_the_original_line_as_snippet() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-cjk-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("a.md"),
        "# 标题
这里写着 ABC 与纪要
",
    )
    .unwrap();
    let hits = search_kb_content(&dir, "纪要", 50, 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, 2);
    // 非 ASCII 查询走「整篇折小写」，片段必须来自原文，不能显示折过的副本。
    assert!(hits[0].snippet.contains("ABC"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cached_bodies_follow_saves_and_external_edits() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-cache-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let note = dir.join("note.md");
    write_text(&note, "第一版 alpha\n").unwrap();
    assert_eq!(search_kb_content(&dir, "alpha", 50, 10).unwrap().len(), 1);

    // 走 write_text 的保存要立刻让缓存失效，否则刚写的内容搜不到。
    write_text(&note, "第二版 beta\n").unwrap();
    assert!(search_kb_content(&dir, "alpha", 50, 10).unwrap().is_empty());
    assert_eq!(search_kb_content(&dir, "beta", 50, 10).unwrap().len(), 1);

    // 外部编辑器改文件（没经过 write_text）：尺寸变了就要重读。
    fs::write(&note, "第三版 gamma，变长了\n").unwrap();
    assert_eq!(search_kb_content(&dir, "gamma", 50, 10).unwrap().len(), 1);
    assert_eq!(search_kb_content(&dir, "gamma", 50, 10).unwrap()[0].line, 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn listing_stamps_feed_the_indexed_search() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-stamp-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.md"), "alpha needle\n").unwrap();
    fs::write(dir.join("b.md"), "beta\n").unwrap();

    // 列目录时就带上 (len, mtime)，搜索才能免掉每文件一次 stat。
    let entries = list_files_recursive(&dir, 50).unwrap();
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let actual = fs::metadata(&entry.path).unwrap();
        assert_eq!(entry.len, actual.len(), "{}", entry.path);
        assert_eq!(entry.mtime, actual.modified().ok(), "{}", entry.path);
    }

    let pairs: Vec<(String, String)> = entries
        .iter()
        .map(|e| (e.path.clone(), e.relative.clone()))
        .collect();
    let stamps: HashMap<String, KbFileStamp> = entries
        .iter()
        .map(|e| (e.path.clone(), (e.len, e.mtime)))
        .collect();
    let indexed = search_kb_indexed_cancellable(&pairs, &stamps, "needle", 10, || false);
    let plain = search_kb_entries_cancellable(&pairs, "needle", 10, || false);
    assert_eq!(indexed.len(), 1);
    assert_eq!(indexed[0].relative, plain[0].relative);

    // 外部改了文件后重新列目录：新戳（长度变了）让缓存失效，零 stat 也不读旧内容。
    let note = dir.join("a.md");
    fs::write(&note, "alpha replaced\n").unwrap();
    let relisted = list_files_recursive(&dir, 50).unwrap();
    let relisted_pairs: Vec<(String, String)> = relisted
        .iter()
        .map(|e| (e.path.clone(), e.relative.clone()))
        .collect();
    let relisted_stamps: HashMap<String, KbFileStamp> = relisted
        .iter()
        .map(|e| (e.path.clone(), (e.len, e.mtime)))
        .collect();
    assert_eq!(
        search_kb_indexed_cancellable(&relisted_pairs, &relisted_stamps, "replaced", 10, || false)
            .len(),
        1
    );

    // 列表没刷新（旧戳）时，缓存只在 CACHE_REVALIDATE_AFTER 窗口内被信任；
    // 过了窗口要 stat 校验并重读，不能一直拿着旧副本。
    let stale = stamps.clone();
    std::thread::sleep(CACHE_REVALIDATE_AFTER + std::time::Duration::from_millis(100));
    let refreshed = search_kb_indexed_cancellable(&pairs, &stale, "replaced", 10, || false);
    assert_eq!(refreshed.len(), 1, "旧列表过了校验窗口要能重读到新内容");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parallel_scan_keeps_file_order_and_hit_cap() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-par-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut entries: Vec<(String, String)> = Vec::new();
    for i in 0..150 {
        let name = format!("n{i:03}.md");
        let body = if i % 3 == 0 {
            format!("line one\nneedle {i}\n")
        } else {
            format!("nothing here {i}\n")
        };
        fs::write(dir.join(&name), body).unwrap();
        entries.push((dir.join(&name).to_string_lossy().to_string(), name));
    }
    let hits = search_kb_entries_cancellable(&entries, "needle", 100, || false);
    assert_eq!(hits.len(), 50);
    // 结果按文件列表顺序返回，和顺序扫描一致。
    let expected: Vec<String> = (0..150)
        .filter(|i| i % 3 == 0)
        .map(|i| format!("n{i:03}.md"))
        .collect();
    let got: Vec<String> = hits.iter().map(|hit| hit.relative.clone()).collect();
    assert_eq!(got, expected);
    // 命数上限依然生效。
    let capped = search_kb_entries_cancellable(&entries, "needle", 7, || false);
    assert_eq!(capped.len(), 7);
    assert_eq!(capped[0].line, 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parses_branch_and_porcelain_lines() {
    let snap = parse_git_status("## main...origin/main [ahead 1]\n M src/a.rs\n?? new.txt\n");
    assert_eq!(snap.branch, "main...origin/main [ahead 1]");
    assert_eq!(snap.changes.len(), 2);
    assert_eq!(snap.changes[0].status, "M");
    assert_eq!(snap.changes[0].path, "src/a.rs");
    assert_eq!(snap.changes[1].status, "??");
    assert_eq!(snap.changes[1].path, "new.txt");
}

#[test]
fn session_worktree_reuses_the_same_directory() {
    let dir = std::env::temp_dir().join(format!(
        "wb-wt-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(&dir)
            .env("GIT_AUTHOR_NAME", "wb")
            .env("GIT_AUTHOR_EMAIL", "wb@example.com")
            .env("GIT_COMMITTER_NAME", "wb")
            .env("GIT_COMMITTER_EMAIL", "wb@example.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init"]);
    git(&["commit", "--allow-empty", "-m", "init"]);
    let first = ensure_session_worktree(&dir, "thread/1").unwrap();
    let second = ensure_session_worktree(&dir, "thread/1").unwrap();
    assert_eq!(first, second);
    assert!(first.join(".git").exists());
    fs::write(first.join("note.txt"), "from-session").unwrap();
    let status = Command::new("git")
        .args(["add", "note.txt"])
        .current_dir(&first)
        .status()
        .unwrap();
    assert!(status.success());
    let status = Command::new("git")
        .args(["commit", "-m", "note"])
        .current_dir(&first)
        .env("GIT_AUTHOR_NAME", "wb")
        .env("GIT_AUTHOR_EMAIL", "wb@example.com")
        .env("GIT_COMMITTER_NAME", "wb")
        .env("GIT_COMMITTER_EMAIL", "wb@example.com")
        .status()
        .unwrap();
    assert!(status.success());
    let merged = merge_session_worktree(&first).unwrap();
    assert!(merged.contains("合并"));
    assert_eq!(
        fs::read_to_string(dir.join("note.txt")).unwrap(),
        "from-session"
    );
    let _ = fs::remove_dir_all(&dir);
}
