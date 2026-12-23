//! 生成实机基线用的数据目录：5000 个「今日」任务 + 1000 条通知，另加一篇长
//! 知识库笔记。配合 `scripts/baseline/` 采样空载 CPU 与滚动帧率。
//!
//! ```bash
//! cargo run -p wb-store --example seed_baseline -- /tmp/wb-baseline [笔记字数]
//! ```
//!
//! 只写数据文件，不改用户真实数据目录（路径由参数决定，内部设 `WB_DATA_DIR`）。

use wb_domain::{NotificationKind, format_local_day};
use wb_store::{MemoryWorkbenchRepository, now_ms};

fn main() {
    let dir = std::env::args()
        .nth(1)
        .expect("用法: seed_baseline <数据目录> [笔记字数]");
    // 笔记默认 1.5 万字。**不能用 5000 字**：一格滚轮约走 3.8 个源码行，25 格/秒
    // × 5 秒 = 125 格就够把 5000 字（43 小节）从首行滚到底，60 格/秒更早。撞底之后
    // 继续发滚轮，滚动位置不变但每格仍会重绘，测到的后半段全是空转帧，不代表阅读
    // 滚动（实测就是这个原因让 60 格/秒的 p95 看着像 115ms）。
    // 加长只增加小节数，单小节内容密度不变，所以排版/语法高亮的单次成本与 5000 字
    // 文档一致；1.5 万字的长度保证 60 格/秒 × 5 秒也留在文档内部。
    let note_chars: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(15_000);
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

    // 长笔记：中英混排 + 标题/列表/代码块，滚动时同时考验排版与语法高亮。
    let vault = std::path::Path::new(&dir).join("vault");
    std::fs::create_dir_all(&vault).expect("创建知识库目录失败");
    let mut note = String::from("# 滚动基线笔记\n\n");
    let para = "这是一段用于滚动帧率基线的正文，包含中文与 English words，以及行内 `code`。\n\n";
    let mut chars = 0usize;
    let mut section = 0usize;
    while chars < note_chars {
        section += 1;
        let block = format!(
            "## 小节 {section}\n\n{para}- 列表项一\n- 列表项二\n\n```rust\nfn tick_{section}() -> usize {{ {section} }}\n```\n\n"
        );
        chars += block.chars().count();
        note.push_str(&block);
    }
    std::fs::write(vault.join("baseline-scroll.md"), note).expect("写笔记失败");

    // 让应用一启动就停在知识库页、并且已经打开那篇笔记（分栏态）：
    // 采滚动帧率就不需要点任何控件，发滚轮事件即可。`lastNotePath` 是既有的
    // 「记住上次打开的笔记」，这里直接写好，省掉一次点击。
    let vault_str = vault.to_string_lossy().to_string();
    let note_str = vault
        .join("baseline-scroll.md")
        .to_string_lossy()
        .to_string();
    let general = wb_domain::GeneralPrefs {
        remember_last_note: true,
        last_note_path: Some(note_str),
        kb_mode: "live".into(),
        ..Default::default()
    };
    let prefs = wb_domain::AppPrefs {
        knowledge_roots: vec![vault_str.clone()],
        knowledge_current: Some(vault_str),
        general,
        session: wb_domain::UiSession {
            nav: Some("knowledge".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    wb_store::save_prefs(&prefs).expect("写入 prefs 失败");

    // 左栏「工作区」来自独立的 `workspaces.json`。不写它，应用会走「还没有工作区」
    // 空态并把主区强制切到 Agent，启动页偏好根本不生效。这里给一个空目录当工作区，
    // 采集期间不会触发文件树扫描的噪音。
    let workspace = std::path::Path::new(&dir).join("workspace");
    std::fs::create_dir_all(&workspace).expect("创建工作区目录失败");
    let workspaces_path =
        wb_store::data_file_path("workspaces.json").expect("定位 workspaces.json 失败");
    let workspaces = serde_json::json!({
        "active": 0,
        "roots": [workspace.to_string_lossy()],
    });
    std::fs::write(
        &workspaces_path,
        serde_json::to_string_pretty(&workspaces).expect("序列化工作区失败"),
    )
    .expect("写入 workspaces.json 失败");

    println!(
        "已生成基线数据：{}（快照 {} 字节，笔记 {} 字 / {section} 小节），启动即打开笔记；知识库 {}",
        dir,
        status.bytes.unwrap_or(0),
        chars,
        vault.display()
    );
}
