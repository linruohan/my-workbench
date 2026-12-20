//! 知识库文件树行渲染。

use super::*;

/// 渲染文件树的一行。点击目录收起/展开，点击文件打开并跳到筛选命中。
pub(super) fn kb_tree_row_element(
    row: &KbTreeRow,
    current: Option<&str>,
    find_query: Option<&str>,
    accent: Hsla,
    muted: Hsla,
    radius: Pixels,
    entity: &WeakEntity<KnowledgePane>,
) -> AnyElement {
    let active = row.file_path.as_deref() == current;
    let label = if row.is_dir {
        format!("{} {}", if row.open { "▾" } else { "▸" }, row.name)
    } else {
        row.name.clone()
    };
    let is_dir = row.is_dir;
    let key = row.key.clone();
    let file_path = row.file_path.clone();
    let row_entity = entity.clone();
    let query_for_click = find_query.map(str::to_string);
    v_flex()
        .id(SharedString::from(format!("kb-tree-{}", row.key)))
        .gap_0p5()
        .py_1()
        .pr_2()
        .pl(px(8. + row.depth as f32 * 14.))
        .rounded(radius)
        .text_xs()
        .overflow_x_hidden()
        .when(active, |row| row.bg(accent))
        .hover(|row| row.bg(accent))
        .cursor_pointer()
        .child(
            div()
                .w_full()
                .overflow_x_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(is_dir, |name| name.text_color(muted))
                .child(label),
        )
        .when_some(row.snippet.clone(), |col, snippet| {
            col.child(
                div()
                    .w_full()
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_xs()
                    .text_color(muted)
                    .child(snippet),
            )
        })
        .on_click(move |_, window, app| {
            let Some(view) = row_entity.upgrade() else {
                return;
            };
            if let Some(path) = file_path.clone() {
                let query = query_for_click.clone();
                view.update(app, |this, cx| {
                    this.open_file(&path, window, cx);
                    if let Some(query) = query.filter(|q| !q.trim().is_empty()) {
                        this.find.update(cx, |input, cx| {
                            input.set_value(query, window, cx);
                        });
                        this.find_next(window, cx);
                    }
                });
            } else {
                let key = key.clone();
                view.update(app, |this, cx| {
                    if !this.expanded.remove(&key) {
                        this.expanded.insert(key);
                    }
                    // 展开状态变了：本帧就要按新状态摊平，不能等到下次 notify。
                    this.tree_flat_sig.clear();
                    cx.notify();
                });
            }
        })
        .into_any_element()
}
