use super::{ScrollOutline, markdown_scroll_outline, preview_markdown_in};

/// §5 基线：5000 字笔记的预览转换 + 滚动大纲构建耗时（不依赖窗口）。
/// 跑法：`cargo test -p wb-app --bin my-workbench -- --ignored --nocapture bench_`
#[test]
#[ignore = "性能基线，用 --ignored 手动跑"]
fn bench_preview_and_outline_5000_chars() {
    let mut body = String::from("# 标题\n\n");
    let mut section = 0;
    while body.chars().count() < 5000 {
        section += 1;
        body.push_str(&format!(
                "## 小节 {section}\n\n一段正文，里面带 `代码`、**强调** 和 [[笔记{}]] 链接。\n\n- 列表项一\n- 列表项二\n\n",
                section % 50
            ));
    }
    let files: Vec<(String, String)> = (0..500)
        .map(|i| (format!("C:/vault/笔记{i}.md"), format!("笔记{i}.md")))
        .collect();

    let started = std::time::Instant::now();
    let preview = preview_markdown_in(&body, &files);
    let preview_cost = started.elapsed();

    let started = std::time::Instant::now();
    let outline = markdown_scroll_outline(&body);
    let outline_cost = started.elapsed();

    println!(
        "bench app/note: chars={} preview={:?} ({} bytes md) outline={:?} ({} items)",
        body.chars().count(),
        preview_cost,
        preview.len(),
        outline_cost,
        outline_items(&outline)
    );
    assert!(!preview.is_empty());
}

fn outline_items(outline: &ScrollOutline) -> usize {
    outline.line_for_item(outline.item_for_line(f32::INFINITY)) as usize + 1
}
