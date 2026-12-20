use super::*;

fn many_tasks(count: usize) -> Vec<Task> {
    // 每 5 条一组：1 个父任务 + 4 个子任务，贴近真实分布。
    let mut tasks = Vec::with_capacity(count);
    let mut created = 0i64;
    while tasks.len() < count {
        created += 1;
        let mut parent = create_task_draft("父任务", None, None, Some(created));
        parent.due_day = Some("2026-12-11".to_string());
        let parent_id = parent.id.clone();
        tasks.push(parent);
        for _ in 0..4 {
            if tasks.len() >= count {
                break;
            }
            created += 1;
            let mut child = create_task_draft("子任务", None, None, Some(created));
            child.parent_id = Some(parent_id.clone());
            tasks.push(child);
        }
    }
    tasks
}

/// §5 基线：5000 任务下「今日」排序与派生统计的单帧准备耗时。
/// 跑法：`cargo test -p wb-domain -- --ignored --nocapture bench_`
#[test]
#[ignore = "性能基线，用 --ignored 手动跑"]
fn bench_today_filter_and_stats_5000() {
    let tasks = many_tasks(5000);
    let today = "2026-12-11";
    let order: Vec<String> = tasks.iter().take(2000).map(|t| t.id.clone()).collect();

    let started = std::time::Instant::now();
    let selected = select_today_tasks(&tasks, today, &order);
    let today_cost = started.elapsed();

    let started = std::time::Instant::now();
    let stats = crate::stats::compute_task_stats(&tasks, today);
    let stats_cost = started.elapsed();

    let started = std::time::Instant::now();
    let filtered = filter_tasks(&tasks, None, Some(false), Some("父任务"));
    let filter_cost = started.elapsed();

    let started = std::time::Instant::now();
    let counts = crate::task::child_counts_by_parent(&tasks);
    let counts_cost = started.elapsed();

    println!(
        "bench domain/5000 tasks: today={:?} ({}) stats={:?} (open {}) filter={:?} ({} rows) child_counts={:?} ({} parents)",
        today_cost,
        selected.len(),
        stats_cost,
        stats.open,
        filter_cost,
        filtered.len(),
        counts_cost,
        counts.len()
    );
}
