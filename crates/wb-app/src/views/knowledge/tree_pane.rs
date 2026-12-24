//! 知识库文件树的面板同步。

use super::*;

pub(super) fn filtered_tree_entries(
    files: &[(String, String)],
    filter_hits: &[(String, String, Option<String>)],
    filter_query: &str,
    filter_raw: &str,
    filter: &str,
    filtering: bool,
) -> Vec<(String, String, Option<String>)> {
    if !filtering {
        files
            .iter()
            .map(|(path, relative)| (path.clone(), relative.clone(), None))
            .collect()
    } else if filter.chars().count() >= 2 && filter_query == filter_raw {
        if filter_hits.is_empty() {
            files
                .iter()
                .filter(|(_, relative)| relative.to_lowercase().contains(filter))
                .map(|(path, relative)| (path.clone(), relative.clone(), None))
                .collect()
        } else {
            filter_hits.to_vec()
        }
    } else {
        files
            .iter()
            .filter(|(_, relative)| relative.to_lowercase().contains(filter))
            .map(|(path, relative)| (path.clone(), relative.clone(), None))
            .collect()
    }
}

pub(super) fn ensure_file_tree(
    pane: &mut KnowledgePane,
    filter_raw: &str,
    filter: &str,
    filtering: bool,
    cx: &mut Context<KnowledgePane>,
) {
    let sig = format!("{}\n{}", pane.listing_rev, filter_raw.trim());
    if pane.tree_sig == sig || pane.tree_pending_sig == sig {
        return;
    }
    pane.tree_pending_sig = sig.clone();
    pane.tree_build_gen = pane.tree_build_gen.wrapping_add(1);
    let generation = pane.tree_build_gen;
    let files = pane.files.clone();
    let filter_hits = pane.filter_hits.clone();
    let filter_query = pane.filter_query.clone();
    let filter_raw = filter_raw.trim().to_string();
    let filter = filter.to_string();
    cx.spawn(async move |this, cx| {
        let nodes = cx
            .background_executor()
            .spawn(async move {
                let entries = filtered_tree_entries(
                    &files,
                    &filter_hits,
                    &filter_query,
                    &filter_raw,
                    &filter,
                    filtering,
                );
                build_kb_tree(&entries)
            })
            .await;
        this.update(cx, |this, cx| {
            if this.tree_build_gen != generation {
                return;
            }
            this.tree_nodes = nodes;
            this.tree_sig = sig;
            this.tree_pending_sig.clear();
            this.tree_flat_sig.clear();
            cx.notify();
        })
        .ok();
    })
    .detach();
}

impl KnowledgePane {
    /// 按当前展开集合 / 筛选状态摊平文件树。树内容、展开项、筛选都没变就直接返回。
    pub(super) fn ensure_tree_rows(&mut self, force_open: bool) {
        let mut keys: Vec<&str> = self.expanded.iter().map(String::as_str).collect();
        keys.sort_unstable();
        let sig = format!(
            "{}\u{1f}{}\u{1f}{}",
            self.tree_sig,
            force_open,
            keys.join("\u{1f}")
        );
        if sig == self.tree_flat_sig {
            return;
        }
        let mut rows = Vec::with_capacity(self.tree_nodes.len());
        flatten_kb_tree(&self.tree_nodes, 0, force_open, &self.expanded, &mut rows);
        self.tree_rows = Rc::new(rows);
        self.tree_flat_sig = sig;
    }

    /// 选中的文件变了就把它露出来；文件在收起的目录里时先展开父目录链，
    /// 否则树里根本没有这一行。返回是否发生了新的定位请求。
    pub(super) fn reveal_current_file(&mut self) -> bool {
        let Some(current) = self.current.clone() else {
            self.revealed_current = None;
            return false;
        };
        if self.revealed_current.as_deref() == Some(current.as_str()) {
            return false;
        }
        self.revealed_current = Some(current.clone());
        let Some((_, relative)) = self.files.iter().find(|(abs, _)| abs == &current) else {
            return false;
        };
        let parts: Vec<&str> = relative
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() < 2 {
            return true;
        }
        let mut changed = false;
        let mut key = String::new();
        for part in &parts[..parts.len() - 1] {
            if !key.is_empty() {
                key.push('/');
            }
            key.push_str(part);
            if self.expanded.insert(key.clone()) {
                changed = true;
            }
        }
        if changed {
            self.tree_flat_sig.clear();
        }
        true
    }

    /// 行数变了才 `reset`：`reset` 要重新测量所有行。
    pub(super) fn sync_tree_list_len(&mut self, len: usize) {
        if self.tree_list_len != len {
            self.tree_list.reset(len);
            self.tree_list_len = len;
        }
    }
}
