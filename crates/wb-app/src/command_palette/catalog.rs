//! 命令面板目录：页面、任务与会话条目。

use super::*;
use super::{KB_INDEX_LIMIT, KbSearchIndex, PaletteItem};

impl CommandPalette {
    pub(super) fn all_items(&self) -> Vec<PaletteItem> {
        let mut items = vec![
            PaletteItem {
                id: "nav-today".into(),
                label: "今日".into(),
                kind: "页面",
                nav: Some(AppNav::Today),
                task_id: None,
                session: None,
                kb_path: None,
            },
            PaletteItem {
                id: "nav-inbox".into(),
                label: "收件箱".into(),
                kind: "页面",
                nav: Some(AppNav::Inbox),
                task_id: None,
                session: None,
                kb_path: None,
            },
            PaletteItem {
                id: "nav-planner".into(),
                label: "计划".into(),
                kind: "页面",
                nav: Some(AppNav::Planner),
                task_id: None,
                session: None,
                kb_path: None,
            },
            PaletteItem {
                id: "nav-timed".into(),
                label: "定时任务".into(),
                kind: "页面",
                nav: Some(AppNav::Timed),
                task_id: None,
                session: None,
                kb_path: None,
            },
            PaletteItem {
                id: "nav-tags".into(),
                label: "标签".into(),
                kind: "页面",
                nav: Some(AppNav::Tags),
                task_id: None,
                session: None,
                kb_path: None,
            },
            PaletteItem {
                id: "nav-kb".into(),
                label: "知识库".into(),
                kind: "页面",
                nav: Some(AppNav::Knowledge),
                task_id: None,
                session: None,
                kb_path: None,
            },
            PaletteItem {
                id: "nav-session".into(),
                label: "会话".into(),
                kind: "页面",
                nav: Some(AppNav::Session),
                task_id: None,
                session: None,
                kb_path: None,
            },
            PaletteItem {
                id: "nav-settings".into(),
                label: "设置".into(),
                kind: "页面",
                nav: Some(AppNav::Settings),
                task_id: None,
                session: None,
                kb_path: None,
            },
        ];
        self.state.with(|s| {
            for t in s.repo.list_tasks().into_iter().filter(|t| !t.is_done) {
                let nav = if t.project_id == wb_domain::INBOX_PROJECT_ID {
                    AppNav::Inbox
                } else {
                    AppNav::Projects
                };
                items.push(PaletteItem {
                    id: format!("task-{}", t.id),
                    label: t.title.clone(),
                    kind: "任务",
                    nav: Some(nav),
                    task_id: Some(t.id),
                    session: None,
                    kb_path: None,
                });
            }
            for p in s
                .repo
                .list_projects()
                .into_iter()
                .filter(|p| p.id != wb_domain::INBOX_PROJECT_ID && !p.is_archived)
            {
                items.push(PaletteItem {
                    id: format!("project-{}", p.id),
                    label: p.title.clone(),
                    kind: "项目",
                    nav: Some(AppNav::Projects),
                    task_id: None,
                    session: None,
                    kb_path: None,
                });
            }
            for tag in s.repo.list_tags() {
                items.push(PaletteItem {
                    id: format!("tag-{}", tag.id),
                    label: format!("#{}", tag.title),
                    kind: "标签",
                    nav: Some(AppNav::Tags),
                    task_id: None,
                    session: None,
                    kb_path: None,
                });
            }
        });
        items
    }

    /// 刷新目录。会话列表由宿主传入：构造或打开面板时宿主实体正在更新，
    /// 这里不能再 `host.read`，否则会触发 GPUI 的 double-lease panic。
    pub fn refresh_catalog(
        &mut self,
        sessions: Vec<(usize, String, String)>,
        cx: &mut Context<Self>,
    ) {
        self.catalog = self.all_items();
        self.session_hits = sessions
            .into_iter()
            .map(|(workspace, session_id, label)| PaletteItem {
                id: format!("session:{workspace}:{session_id}"),
                label,
                kind: "会话",
                nav: Some(AppNav::Session),
                task_id: None,
                session: Some((workspace, session_id)),
                kb_path: None,
            })
            .collect();
        self.catalog.extend(self.session_hits.iter().cloned());
        self.catalog_gen = self.catalog_gen.wrapping_add(1);
        let generation = self.catalog_gen;
        let root = self.state.with(|s| {
            s.prefs
                .knowledge_current
                .clone()
                .or_else(|| s.prefs.knowledge_roots.first().cloned())
        });
        let Some(root) = root else {
            return;
        };
        let root_for_list = root.clone();
        let root_for_index = root.clone();
        cx.spawn(async move |this, cx| {
            let (kb_items, entries, stamps, truncated) = cx
                .background_executor()
                .spawn(async move {
                    // 快速打开的文件目录：以前上限 400 且静默截断，个人库稍微大一点
                    // 就「搜不到某个笔记」。这里提到 2000，正文搜索复用同一份索引；
                    // 撞到上限时把截断标记一起带上来，在面板底部说明。
                    let (files, truncated) = wb_host::list_files_recursive_capped(
                        std::path::Path::new(&root_for_list),
                        KB_INDEX_LIMIT,
                    )
                    .unwrap_or_default();
                    let mut entries = Vec::with_capacity(files.len());
                    let mut stamps = HashMap::with_capacity(files.len());
                    let mut kb_items = Vec::new();
                    for file in files.into_iter().filter(|entry| !entry.is_dir) {
                        entries.push((file.path.clone(), file.relative.clone()));
                        stamps.insert(file.path.clone(), (file.len, file.mtime));
                        kb_items.push(PaletteItem {
                            id: format!("kb-{}", file.path),
                            label: file.relative,
                            kind: "知识库",
                            nav: Some(AppNav::Knowledge),
                            task_id: None,
                            session: None,
                            kb_path: Some(file.path),
                        });
                    }
                    (kb_items, entries, stamps, truncated)
                })
                .await;
            this.update(cx, |this, cx| {
                if this.catalog_gen != generation {
                    return;
                }
                this.catalog.retain(|item| item.kind != "知识库");
                this.catalog.extend(kb_items);
                this.kb_index = Some(Arc::new(KbSearchIndex {
                    root: root_for_index,
                    entries,
                    stamps,
                    truncated,
                }));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 只替换会话条目，不重扫知识库目录。
    pub fn replace_session_hits(
        &mut self,
        sessions: Vec<(usize, String, String)>,
        cx: &mut Context<Self>,
    ) {
        self.session_hits = sessions
            .into_iter()
            .map(|(workspace, session_id, label)| PaletteItem {
                id: format!("session:{workspace}:{session_id}"),
                label,
                kind: "会话",
                nav: Some(AppNav::Session),
                task_id: None,
                session: Some((workspace, session_id)),
                kb_path: None,
            })
            .collect();
        self.catalog.retain(|item| item.kind != "会话");
        self.catalog.extend(self.session_hits.iter().cloned());
        cx.notify();
    }
}
