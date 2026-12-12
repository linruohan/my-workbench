//! 生成实机基线用的数据目录：5000 个「今日」任务 + 1000 条通知，另加一篇 5000 字
//! 的知识库笔记。配合 `scripts/baseline/` 采样空载 CPU 与滚动帧率。
//!
//! ```bash
//! cargo run -p wb-store --example seed_baseline -- /tmp/wb-baseline
//! WB_DATA_DIR=/tmp/wb-baseline target/debug/my-workbench.exe
//! ```
//!
//! 只写数据文件，不改用户真实数据目录（路径由参数决定，内部设 `WB_DATA_DIR`）。

use wb_domain::{NotificationKind, format_local_day, now_ms};
use wb_store::MemoryWorkbenchRepository;

fn main() {
    let dir = std::env::args()
        .nth(1)
        .expect("用法: seed_baseline <数据目录>");
    std::fs::create_dir_all(&dir).expect("创建数据目录失败");
    // SAFETY: 示例程序在单线程的最早阶段设置，之后才用到其它线程。
    unsafe { std::env::set_var("WB_DATA_DIR", &dir) };

    let mut repo = MemoryWorkbenchRepository::new();
    let today = format_local_day(now_ms());
    for i in 0..5000 {
        let mut task = repo.create_task(&format!("基线任务 {i}"), None);
        // 今日计划：把 5000 条都压进「今日」列表，最大化的正是渲染与派生统计。
        task.due_day = Some(today.clone());
        task.time_estimate = (i % 5) * 15;
        repo.upsert_task(task);
    }
    for i in 0..1000 {
        repo.push_notification(
            if i % 2 == 0 {
                NotificationKind::TaskRemind
            } else {
                NotificationKind::System
            },
            &format!("基线通知 {i}"),
            "用于空载 CPU 采样：面板关闭时不进渲染路径，标题栏只读计数。",
            None,
        );
    }

    let messages_serial = repo.agent_messages_serial();
    let snapshot = repo.export_snapshot();
    let status = wb_store::save_snapshot(snapshot, messages_serial).expect("写入快照失败");

    // 5000 字笔记：中英混排 + 标题/列表/代码块，滚动时同时考验排版与语法高亮。
    let vault = std::path::Path::new(&dir).join("vault");
    std::fs::create_dir_all(&vault).expect("创建知识库目录失败");
    let mut note = String::from("# 滚动基线笔记\n\n");
    let para = "这是一段用于滚动帧率基线的正文，包含中文与 English words，以及行内 `code`。\n\n";
    let mut chars = 0usize;
    let mut section = 0usize;
    while chars < 5000 {
        section += 1;
        let block = format!(
            "## 小节 {section}\n\n{para}- 列表项一\n- 列表项二\n\n```rust\nfn tick_{section}() -> usize {{ {section} }}\n```\n\n"
        );
        chars += block.chars().count();
        note.push_str(&block);
    }
    std::fs::write(vault.join("baseline-scroll.md"), note).expect("写笔记失败");

    // 让应用一启动就停在知识库页，脚本只需要点开那篇笔记就能滚。
    let vault_str = vault.to_string_lossy().to_string();
    let prefs = wb_domain::AppPrefs {
        knowledge_roots: vec![vault_str.clone()],
        knowledge_current: Some(vault_str),
        session: wb_domain::UiSession {
            nav: Some("knowledge".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    wb_store::save_prefs(&prefs).expect("写入 prefs 失败");

    println!(
        "已生成基线数据：{}（快照 {} 字节）；知识库 {}",
        dir,
        status.bytes.unwrap_or(0),
        vault.display()
    );
}
