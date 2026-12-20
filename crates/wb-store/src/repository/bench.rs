use super::*;

/// §1.4 基线：一次改动触发的「整份快照导出 + 序列化」成本。
/// 跑法：`cargo test -p wb-store -- --ignored --nocapture bench_`
#[test]
#[ignore = "性能基线，用 --ignored 手动跑"]
fn bench_snapshot_export_and_serialize_5000() {
    let mut repo = MemoryWorkbenchRepository::new();
    let mut created = 0i64;
    for i in 0..5000 {
        created += 1;
        let mut task = create_task_draft(&format!("任务 {i}"), None, None, Some(created));
        task.due_day = Some("2026-12-11".into());
        if i % 10 == 0 {
            task.is_done = true;
        }
        repo.upsert_task(task);
    }
    for i in 0..1000 {
        repo.push_notification(NotificationKind::System, "提醒", &format!("正文 {i}"), None);
    }
    let today_order: Vec<String> = repo
        .list_tasks()
        .iter()
        .take(2000)
        .map(|task| task.id.clone())
        .collect();
    repo.set_today_order(today_order);

    let started = std::time::Instant::now();
    let snapshot = repo.export_snapshot_index_only();
    let export_cost = started.elapsed();

    let started = std::time::Instant::now();
    let json = serde_json::to_string(&snapshot).expect("serialize snapshot");
    let serialize_cost = started.elapsed();

    println!(
        "bench store/5000 tasks + 1000 notifications: export={:?} serialize={:?} bytes={}",
        export_cost,
        serialize_cost,
        json.len()
    );
    assert!(json.len() > 1000);
}

/// 墓碑对保存路径的代价：快照要到 4000 条上限才会停，所以测「满额」这一档。
///
/// 关键是不能用「删掉 4000 个任务」来造墓碑 —— 那会把任务集一起变小，
/// 快照瘦下来的收益会盖掉墓碑的成本，比出来的数是反的。这里用相同的
/// 5000 个任务，只额外挂 4000 条指向不存在实体的墓碑。
///
/// 跑法：`cargo test -p wb-store --lib --release -- --ignored --nocapture bench_`
#[test]
#[ignore = "性能基线，用 --ignored 手动跑"]
fn bench_tombstones_at_cap() {
    let mut repo = MemoryWorkbenchRepository::new();
    let mut created = 0i64;
    for i in 0..5000 {
        created += 1;
        let mut task = create_task_draft(&format!("任务 {i}"), None, None, Some(created));
        task.due_day = Some("2026-12-11".into());
        repo.upsert_task(task);
    }
    for i in 0..1000 {
        repo.push_notification(NotificationKind::System, "提醒", &format!("正文 {i}"), None);
    }

    let dir = std::env::temp_dir().join(format!("wb-tombstone-bench-{}", now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let serial = repo.agent_messages_serial();

    // 单次采样会被杀毒与 GC 抖动带偏（首轮跑出过 serialize 1.7ms → 6.8ms 的假差），
    // 所以每项都跑几轮取最小值，与 dev.md 里「用最小值比较」的口径一致。
    let measure = |repo: &MemoryWorkbenchRepository, label: &str, dir: &std::path::Path| {
        const ROUNDS: usize = 5;
        let mut export = std::time::Duration::MAX;
        let mut serialize = std::time::Duration::MAX;
        let mut bytes = 0usize;
        for _ in 0..ROUNDS {
            let started = std::time::Instant::now();
            let snapshot = repo.export_snapshot_index_only();
            export = export.min(started.elapsed());
            let started = std::time::Instant::now();
            let json = serde_json::to_string(&snapshot).expect("serialize snapshot");
            serialize = serialize.min(started.elapsed());
            bytes = json.len();
        }
        let mut save = std::time::Duration::MAX;
        for _ in 0..ROUNDS {
            let started = std::time::Instant::now();
            crate::persist::save_snapshot_into(dir, repo.export_snapshot(), serial)
                .expect("save snapshot");
            save = save.min(started.elapsed());
        }
        println!(
            "bench store/tombstones {label}: tombstones={} export={:?} serialize={:?} \
                 save={:?} bytes={}（{ROUNDS} 轮最小值）",
            repo.tombstones().len(),
            export,
            serialize,
            save,
            bytes
        );
    };

    measure(&repo, "none", dir.as_path());

    // 每条墓碑单独一个 id，模拟「删过 4000 个不同实体」。
    let started = std::time::Instant::now();
    for i in 0..MAX_TOMBSTONES {
        repo.record_tombstone(wb_domain::TombstoneKind::Task, &format!("ghost-task-{i}"));
    }
    println!(
        "bench store/tombstones fill {} records: {:?}（平均 {:?}/次）",
        MAX_TOMBSTONES,
        started.elapsed(),
        started.elapsed() / MAX_TOMBSTONES as u32
    );

    measure(&repo, "cap", dir.as_path());

    // 到上限之后再删：每次都要 retain 一遍 + 排序裁剪，是最坏情况。
    let started = std::time::Instant::now();
    for i in 0..200 {
        let task = repo.create_task(&format!("临时 {i}"), None);
        repo.delete_task(&task.id);
    }
    println!(
        "bench store/tombstones 200 delete at cap: {:?}（平均 {:?}/次）",
        started.elapsed(),
        started.elapsed() / 200u32
    );

    assert!(repo.tombstones().len() <= MAX_TOMBSTONES);
    let _ = std::fs::remove_dir_all(&dir);
}

/// §下一轮起点① 基线：400 会话 × 8 条消息里搜正文，并模拟命令面板
/// 对每个命中线程取片段。跑法：`cargo test -p wb-store --lib -- --ignored --nocapture bench_agent_thread_body_search`。
#[test]
#[ignore = "性能基线，用 --ignored 手动跑"]
fn bench_agent_thread_body_search_3200() {
    let mut repo = MemoryWorkbenchRepository::new();
    for t in 0..400 {
        let tid = format!("t{t}");
        for m in 0..8 {
            let body =
                format!("会话 {t} 的第 {m} 条消息，讨论语音识别与解析器重构方案 needle-token");
            repo.upsert_agent_message(AgentMessage {
                id: format!("{tid}-m{m}"),
                thread_id: tid.clone(),
                role: wb_domain::AgentRole::User,
                content: body,
                tool_name: None,
                tool_call_id: None,
                tool_calls_json: None,
                duration_ms: None,
                created_at: now_ms() + m,
            });
        }
    }
    const ROUNDS: usize = 5;
    let mut best = std::time::Duration::MAX;
    let mut hits = std::collections::HashSet::new();
    for _ in 0..ROUNDS {
        let started = std::time::Instant::now();
        hits = repo.agent_thread_ids_matching("needle-token");
        for id in &hits {
            let _ = repo.agent_message_excerpt(id, "needle-token");
        }
        best = best.min(started.elapsed());
    }
    println!(
        "bench store/agent-thread-body-search 3200 msgs / {} hits: {:?}（{ROUNDS} 轮最小值）",
        hits.len(),
        best
    );
    assert_eq!(hits.len(), 400);
}
