//! 知识库文件树：建树与摊平。

use super::*;

pub(super) fn build_kb_tree(entries: &[(String, String, Option<String>)]) -> Vec<KbTreeNode> {
    let mut roots = Vec::new();
    for (path, relative, snippet) in entries {
        let parts: Vec<&str> = relative
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        insert_kb_node(&mut roots, &parts, path, "", snippet.clone());
    }
    sort_kb_tree(&mut roots);
    roots
}

pub(super) fn insert_kb_node(
    nodes: &mut Vec<KbTreeNode>,
    parts: &[&str],
    path: &str,
    parent_key: &str,
    snippet: Option<String>,
) {
    let name = parts[0];
    let key = if parent_key.is_empty() {
        name.to_string()
    } else {
        format!("{parent_key}/{name}")
    };
    if parts.len() == 1 {
        if let Some(existing) = nodes
            .iter_mut()
            .find(|node| node.file_path.is_some() && node.name == name)
        {
            if snippet.is_some() {
                existing.snippet = snippet;
            }
            return;
        }
        nodes.push(KbTreeNode {
            name: name.to_string(),
            key,
            file_path: Some(path.to_string()),
            snippet,
            children: Vec::new(),
        });
        return;
    }
    if let Some(index) = nodes
        .iter()
        .position(|node| node.file_path.is_none() && node.name == name)
    {
        let dir_key = nodes[index].key.clone();
        insert_kb_node(
            &mut nodes[index].children,
            &parts[1..],
            path,
            &dir_key,
            snippet,
        );
        return;
    }
    let mut dir = KbTreeNode {
        name: name.to_string(),
        key: key.clone(),
        file_path: None,
        snippet: None,
        children: Vec::new(),
    };
    insert_kb_node(&mut dir.children, &parts[1..], path, &key, snippet);
    nodes.push(dir);
}

pub(super) fn sort_kb_tree(nodes: &mut [KbTreeNode]) {
    nodes.sort_by(|a, b| {
        a.file_path
            .is_some()
            .cmp(&b.file_path.is_some())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    for node in nodes.iter_mut() {
        sort_kb_tree(&mut node.children);
    }
}

/// 文件树的一行（已按展开状态摊平）。
#[derive(Clone)]
pub(super) struct KbTreeRow {
    pub(super) depth: usize,
    pub(super) key: String,
    pub(super) name: String,
    pub(super) is_dir: bool,
    /// 目录是否展开（文件恒为 false）。
    pub(super) open: bool,
    pub(super) file_path: Option<String>,
    pub(super) snippet: Option<String>,
}

/// 把树按「当前展开了哪些目录」摊平成行。
///
/// 原来 `kb_tree_rows` 边递归边构造元素，库上千篇时每次 notify 都要把可见行
/// 全部重建成元素；摊平后只有行数据，虚拟列表只构造视口内的那几行。
pub(super) fn flatten_kb_tree(
    nodes: &[KbTreeNode],
    depth: usize,
    force_open: bool,
    expanded: &HashSet<String>,
    out: &mut Vec<KbTreeRow>,
) {
    for node in nodes {
        let is_dir = node.file_path.is_none();
        let open = is_dir && (force_open || expanded.contains(&node.key));
        out.push(KbTreeRow {
            depth,
            key: node.key.clone(),
            name: node.name.clone(),
            is_dir,
            open,
            file_path: node.file_path.clone(),
            snippet: node.snippet.clone(),
        });
        if open {
            flatten_kb_tree(&node.children, depth + 1, force_open, expanded, out);
        }
    }
}
