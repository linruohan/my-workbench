//! 知识库文件树的面板同步。

use super::*;

pub(super) fn ensure_file_tree(
    pane: &mut KnowledgePane,
    filter_raw: &str,
    filter: &str,
    filtering: bool,
) {
    let sig = format!("{}\n{}", pane.listing_rev, filter_raw.trim());
    if pane.tree_sig == sig {
        return;
    }
    let entries: Vec<(String, String, Option<String>)> = if !filtering {
        pane.files
            .iter()
            .map(|(path, relative)| (path.clone(), relative.clone(), None))
            .collect()
    } else if filter.chars().count() >= 2 && pane.filter_query == filter_raw.trim() {
        if pane.filter_hits.is_empty() {
            pane.files
                .iter()
                .filter(|(_, relative)| relative.to_lowercase().contains(filter))
                .map(|(path, relative)| (path.clone(), relative.clone(), None))
                .collect()
        } else {
            pane.filter_hits.clone()
        }
    } else {
        pane.files
            .iter()
            .filter(|(_, relative)| relative.to_lowercase().contains(filter))
            .map(|(path, relative)| (path.clone(), relative.clone(), None))
            .collect()
    };
    pane.tree_nodes = build_kb_tree(&entries);
    pane.tree_sig = sig;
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
