use super::*;
use std::collections::HashMap;

/// 命令面板的正文搜索：原来每次按键都 `search_kb_content`（重扫目录 + 只扫前
/// 400 篇），现在复用列目录结果走 `search_kb_indexed_cancellable`（2000 篇）。
///
/// 跑法：`cargo test -p wb-host --lib -- --ignored --nocapture bench_palette_search`
#[test]
#[ignore]
fn bench_palette_search_indexed_vs_scan_2000_files() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-palette-bench-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let filler = "笔记正文，包含一些常见的词与句子。".repeat(60);
    for i in 0..2000 {
        let body = format!(
            "# 笔记 {i}
{filler}
唯一标记 token-{i}
{filler}
",
            filler = filler
        );
        fs::write(dir.join(format!("note-{i}.md")), body).unwrap();
    }
    let listed = list_files_recursive(&dir, 100_000).unwrap();
    let entries: Vec<(String, String)> = listed
        .iter()
        .filter(|entry| !entry.is_dir)
        .map(|entry| (entry.path.clone(), entry.relative.clone()))
        .collect();
    let stamps: HashMap<String, KbFileStamp> = listed
        .iter()
        .map(|entry| (entry.path.clone(), (entry.len, entry.mtime)))
        .collect();

    // 原路径：每次按键重新扫盘，只扫前 400 篇。
    let started = std::time::Instant::now();
    let scan = search_kb_content(&dir, "token-1500", 400, 12).unwrap_or_default();
    let scan_cost = started.elapsed();

    // 新路径：复用列目录结果与正文缓存。
    let mut indexed_best = std::time::Duration::from_secs(60);
    let mut indexed = Vec::new();
    for _ in 0..5 {
        let started = std::time::Instant::now();
        indexed = search_kb_indexed_cancellable(&entries, &stamps, "token-1500", 12, || false);
        indexed_best = indexed_best.min(started.elapsed());
    }
    println!(
        "bench host/palette {} files: scan400={:?} (hits {}) indexed={:?} (hits {})",
        entries.len(),
        scan_cost,
        scan.len(),
        indexed_best,
        indexed.len()
    );
    // 第 1500 号文件在前 400 篇之外：原路径搜不到，新路径能搜到。
    assert!(scan.is_empty());
    assert_eq!(indexed.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

/// §5 基线：知识库检索在「冷缓存 / 热缓存」下的耗时。
/// 跑法：`cargo test -p wb-host --lib --release -- --ignored --nocapture bench_`
#[test]
#[ignore = "性能基线，用 --ignored 手动跑"]
fn bench_search_2000_files() {
    let dir = std::env::temp_dir().join(format!(
        "wb-kb-bench-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // 2000 篇 × 约 8KB ≈ 16MB，接近个人库的中位数。
    let filler = "笔记正文，包含一些常见的词与句子。".repeat(60);
    for i in 0..2000 {
        let body = format!(
            "# 笔记 {i}\n{filler}\n唯一标记 token-{i}\n{filler}\n",
            filler = filler
        );
        fs::write(dir.join(format!("note-{i}.md")), body).unwrap();
    }
    // 面板的真实路径：列目录一次拿 `(len, mtime)`，之后每次按键只按戳查缓存。
    let started = std::time::Instant::now();
    let listed = list_files_recursive(&dir, 100_000).unwrap();
    let list_cost = started.elapsed();
    let entries: Vec<(String, String)> = listed
        .iter()
        .filter(|entry| !entry.is_dir)
        .map(|entry| (entry.path.clone(), entry.relative.clone()))
        .collect();
    let stamps: HashMap<String, KbFileStamp> = listed
        .iter()
        .map(|entry| (entry.path.clone(), (entry.len, entry.mtime)))
        .collect();

    let started = std::time::Instant::now();
    let cold = search_kb_indexed_cancellable(&entries, &stamps, "token-1500", 80, || false);
    let cold_cost = started.elapsed();

    // 连跑几次取最小值：临时目录刚写完，杀毒软件会让前几次的 stat 明显偏慢，
    // 平均值会把「代码本身的成本」淹没掉。
    let mut warm_best = std::time::Duration::from_secs(60);
    let mut warm = Vec::new();
    for _ in 0..5 {
        let started = std::time::Instant::now();
        warm = search_kb_indexed_cancellable(&entries, &stamps, "token-1500", 80, || false);
        warm_best = warm_best.min(started.elapsed());
    }
    let warm_cost = warm_best;

    // 命中面很宽的词：验证并行扫描在「最后一个文件才命中」时也要读完。
    let started = std::time::Instant::now();
    let wide = search_kb_indexed_cancellable(&entries, &stamps, "笔记正文", 80, || false);
    let wide_cost = started.elapsed();

    println!(
        "bench host/{} files: list={:?} cold={:?} (hits {}) warm={:?} (hits {}) wide={:?} (hits {})",
        entries.len(),
        list_cost,
        cold_cost,
        cold.len(),
        warm_cost,
        warm.len(),
        wide_cost,
        wide.len()
    );
    assert_eq!(cold.len(), 1);
    assert_eq!(wide.len(), 80);
    let _ = fs::remove_dir_all(&dir);
}

/// 决定「要不要上 FTS5」的规模扫描：单库 2000 / 5000 / 10000 篇同尺寸笔记，
/// 看冷搜索（首次全量读盘）什么时候过 1 秒。文档里挂起 FTS5 的前提就是
/// 「库大到扫描超过 1 秒」，这个基准把这个判断变成可复现的数字。
///
/// 跑法：`cargo test -p wb-host --lib --release -- --ignored --nocapture bench_search_vault_scaling`
#[test]
#[ignore = "性能基线，用 --ignored 手动跑（会写几百 MB 临时文件）"]
fn bench_search_vault_scaling() {
    let filler = "笔记正文，包含一些常见的词与句子。".repeat(60);
    for files in [2000usize, 5000, 10_000] {
        let dir = std::env::temp_dir().join(format!(
            "wb-kb-scale-{}-{}",
            files,
            chrono::Utc::now().timestamp_millis()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..files {
            let body = format!(
                "# 笔记 {i}
{filler}
唯一标记 token-{i}
",
                filler = filler
            );
            fs::write(dir.join(format!("note-{i}.md")), body).unwrap();
        }
        let listed = list_files_recursive(&dir, 100_000).unwrap();
        let pairs: Vec<(String, String)> = listed
            .iter()
            .map(|e| (e.path.clone(), e.relative.clone()))
            .collect();
        let stamps: HashMap<String, KbFileStamp> = listed
            .iter()
            .map(|e| (e.path.clone(), (e.len, e.mtime)))
            .collect();
        let target = format!("token-{}", files - 1);

        let started = std::time::Instant::now();
        let cold = search_kb_indexed_cancellable(&pairs, &stamps, &target, 80, || false);
        let cold_cost = started.elapsed();
        let mut warm_best = std::time::Duration::from_secs(60);
        for _ in 0..3 {
            let started = std::time::Instant::now();
            search_kb_indexed_cancellable(&pairs, &stamps, &target, 80, || false);
            warm_best = warm_best.min(started.elapsed());
        }
        let bytes: u64 = listed.iter().map(|e| e.len).sum();
        println!(
            "bench scale files={files} bytes={:.1}MB cold={cold_cost:?} warm={warm_best:?} hits={}",
            bytes as f64 / 1024.0 / 1024.0,
            cold.len()
        );
        assert_eq!(cold.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
