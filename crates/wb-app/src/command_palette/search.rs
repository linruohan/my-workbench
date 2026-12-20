//! 命令面板知识库正文搜索。

use super::*;
use super::{BODY_HIT_LIMIT, BODY_SCAN_FILE_LIMIT, PaletteItem};

impl CommandPalette {
    pub(super) fn schedule_body_search(&mut self, cx: &mut Context<Self>) {
        let raw = self.query.read(cx).value().to_string();
        let query = raw.trim().to_string();
        let generation = self.search_gen.fetch_add(1, Ordering::Relaxed) + 1;
        if query.chars().count() < 2 {
            self.body_for.clear();
            self.body_hits.clear();
            self.body_truncated = false;
            return;
        }
        let root = self.state.with(|s| {
            s.prefs
                .knowledge_current
                .clone()
                .or_else(|| s.prefs.knowledge_roots.first().cloned())
        });
        let query_for_search = query.clone();
        let index = self.kb_index.clone();
        let gen_handle = self.search_gen.clone();
        cx.spawn(async move |this, cx| {
            // 200ms 去抖：连续敲键只让最后一版落到磁盘扫描上。
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let still_current = this
                .update(cx, |this, _| {
                    this.search_gen.load(Ordering::Relaxed) == generation
                })
                .unwrap_or(false);
            if !still_current {
                return;
            }
            let hits = cx
                .background_executor()
                .spawn(async move {
                    // 有列目录结果就直接走索引（暖缓存的正文按 `(len, mtime)` 校验，
                    // 不再每次按键重扫目录）；根变了或列表还没回来才回落扫盘。
                    let indexed = index
                        .as_ref()
                        .filter(|idx| root.as_deref() == Some(idx.root.as_str()));
                    if let Some(idx) = indexed {
                        let gen_for_scan = gen_handle.clone();
                        wb_host::search_kb_indexed_cancellable(
                            &idx.entries,
                            &idx.stamps,
                            &query_for_search,
                            BODY_HIT_LIMIT,
                            move || gen_for_scan.load(Ordering::Relaxed) != generation,
                        )
                    } else if let Some(root) = root {
                        // 被取代的扫描在下一个文件前退出，不再白扫整库。
                        let gen_for_scan = gen_handle.clone();
                        wb_host::search_kb_content_cancellable(
                            std::path::Path::new(&root),
                            &query_for_search,
                            BODY_SCAN_FILE_LIMIT,
                            BODY_HIT_LIMIT,
                            move || gen_for_scan.load(Ordering::Relaxed) != generation,
                        )
                        .unwrap_or_default()
                    } else {
                        Vec::new()
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.search_gen.load(Ordering::Relaxed) != generation {
                    return;
                }
                if this.query.read(cx).value().trim() != query {
                    return;
                }
                this.body_for = query.clone();
                // 命中数正好等于上限就是可能还有更多（搜索本身不报是否截断）。
                this.body_truncated = hits.len() >= BODY_HIT_LIMIT;
                this.body_hits = hits
                    .into_iter()
                    .map(|hit| {
                        let label = if hit.line > 0 {
                            format!("{} · L{} · {}", hit.relative, hit.line, hit.snippet)
                        } else {
                            hit.relative.clone()
                        };
                        PaletteItem {
                            id: format!("kb-body-{}", hit.path),
                            label,
                            kind: if hit.line > 0 { "正文" } else { "知识库" },
                            nav: Some(AppNav::Knowledge),
                            task_id: None,
                            session: None,
                            kb_path: Some(hit.path),
                        }
                    })
                    .collect();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
