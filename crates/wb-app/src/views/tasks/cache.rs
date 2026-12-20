//! 任务页派生缓存与筛选。

use super::*;

impl TasksPane {
    pub(super) fn ensure_task_cache(&mut self) {
        let rev = self.state.with(|s| s.repo.data_revision());
        if self.task_cache_rev != rev {
            self.task_cache = self.state.with(|s| s.repo.list_tasks());
            self.task_cache_rev = rev;
        }
        let today = self.state.today();
        if self.task_derived_rev != rev || self.task_stats_today != today {
            self.child_counts = Rc::new(
                child_counts_by_parent(&self.task_cache)
                    .into_iter()
                    .map(|(parent, counts)| (parent.to_string(), counts))
                    .collect::<HashMap<_, _>>(),
            );
            self.task_stats = compute_task_stats(&self.task_cache, &today);
            self.task_stats_today = today;
            // 标签也一次算完：否则每帧都要为每个可见任务重新拼一遍。
            let state = self.state.clone();
            let tasks = &self.task_cache;
            self.tags_by_task = Rc::new(state.with(|s| {
                tasks
                    .iter()
                    .map(|task| {
                        let label = s
                            .repo
                            .tags_for_task(&task.id)
                            .into_iter()
                            .map(|t| format!("#{}", t.title))
                            .collect::<Vec<_>>()
                            .join(" ");
                        (task.id.clone(), label)
                    })
                    .collect()
            }));
            self.task_derived_rev = rev;
        }
    }

    /// 当前页的任务行与扁平化的虚拟列表行；两者同源同缓存。
    /// 行数变了才 `reset`：`reset` 会重新测量全部行，代价不小。
    /// 行数没变但内容变了（改标题 / 勾选 / 换视图长度巧合相同）改走 `remeasure_items`：
    /// 只把区间标回未测、保留滚动锚，比整份 reset 便宜，也不会丟滚动位置。
    pub(super) fn sync_list_len(&mut self, len: usize) {
        let signature = self
            .rows_cache
            .as_ref()
            .map(|cache| cache.signature)
            .unwrap_or(0);
        if self.list_len != len {
            self.list_state.reset(len);
        } else if self.list_signature != signature {
            self.list_state.remeasure_items(0..len);
        }
        self.list_len = len;
        self.list_signature = signature;
    }

    pub(super) fn filtered_tasks(&mut self) -> FilteredRows {
        self.ensure_task_cache();
        let (rev, nav, project_id, tag_id) = self.state.with(|s| {
            (
                s.repo.data_revision(),
                s.nav,
                s.active_project_id.clone(),
                s.active_tag_id.clone(),
            )
        });
        let today = self.state.today();
        if let Some(cache) = self.rows_cache.as_ref()
            && cache.rev == rev
            && cache.nav == nav
            && cache.today == today
            && cache.project_id == project_id
            && cache.tag_id == tag_id
        {
            return (
                cache.title.clone(),
                cache.rows.clone(),
                cache.list_rows.clone(),
            );
        }
        let state = self.state.clone();
        let all = &self.task_cache;
        let (title, rows, list_rows, signature) = state.with(|s| {
            let roots: Vec<Task> = match nav {
                AppNav::Today => select_today_tasks(all, &today, s.repo.today_order())
                    .into_iter()
                    .cloned()
                    .collect(),
                AppNav::Inbox => filter_tasks(all, Some(INBOX_PROJECT_ID), Some(false), None)
                    .into_iter()
                    .filter(|t| t.parent_id.is_none())
                    .cloned()
                    .collect(),
                AppNav::Done => filter_tasks(all, None, Some(true), None)
                    .into_iter()
                    .filter(|t| t.parent_id.is_none())
                    .cloned()
                    .collect(),
                AppNav::Planner => select_planner_tasks(all)
                    .into_iter()
                    .filter(|t| t.parent_id.is_none())
                    .cloned()
                    .collect(),
                AppNav::Projects => {
                    let pid = s
                        .active_project_id
                        .clone()
                        .unwrap_or_else(|| INBOX_PROJECT_ID.to_string());
                    filter_tasks(all, Some(&pid), Some(false), None)
                        .into_iter()
                        .filter(|t| t.parent_id.is_none())
                        .cloned()
                        .collect()
                }
                AppNav::Tags => {
                    if let Some(tid) = s.active_tag_id.as_deref() {
                        all.iter()
                            .filter(|t| {
                                t.parent_id.is_none()
                                    && !t.is_done
                                    && s.repo.task_has_tag(&t.id, tid)
                            })
                            .cloned()
                            .collect()
                    } else {
                        // 未选标签：展示所有带标签的未完成根任务
                        all.iter()
                            .filter(|t| {
                                t.parent_id.is_none()
                                    && !t.is_done
                                    && !s.repo.tags_for_task(&t.id).is_empty()
                            })
                            .cloned()
                            .collect()
                    }
                }
                _ => all
                    .iter()
                    .filter(|t| t.parent_id.is_none() && !t.is_done && is_today_member(t, &today))
                    .cloned()
                    .collect(),
            };
            let include_done_kids = nav == AppNav::Done;
            // 子任务归组只扫一次，避免每个根任务都把全部任务扫一遍（旧实现 O(根数 × 任务数)）。
            let kids_by_parent = child_index(all);
            let mut list = Vec::with_capacity(roots.len() + roots.len() / 2);
            for root in roots {
                let rid = root.id.clone();
                list.push((root, 0usize));
                if let Some(kids) = kids_by_parent.get(rid.as_str()) {
                    list.extend(
                        kids.iter()
                            .filter(|t| include_done_kids || !t.is_done)
                            .map(|t| ((*t).clone(), 1usize)),
                    );
                }
            }
            let list_rows: Vec<TaskListRow> = if nav == AppNav::Planner {
                // 计划页按计划日分组，只展示根任务：组头 + 任务行一起摊平成行。
                let roots: Vec<Task> = list
                    .iter()
                    .filter(|(_, depth)| *depth == 0)
                    .map(|(task, _)| task.clone())
                    .collect();
                let mut rows = Vec::with_capacity(roots.len() + 8);
                for (day, day_tasks) in group_tasks_by_plan_day(&roots) {
                    rows.push(TaskListRow::Header {
                        day,
                        count: day_tasks.len(),
                    });
                    rows.extend(day_tasks.into_iter().map(|task| TaskListRow::Task {
                        task: Box::new(task),
                        indent: 0,
                    }));
                }
                rows
            } else {
                list.iter()
                    .map(|(task, indent)| TaskListRow::Task {
                        task: Box::new(task.clone()),
                        indent: *indent,
                    })
                    .collect()
            };
            // 行内容指纹：行数不变但内容变化时 sync_list_len 要触发 remeasure。
            let signature = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::hash::DefaultHasher::new();
                for row in &list_rows {
                    match row {
                        TaskListRow::Header { day, count } => {
                            0u8.hash(&mut hasher);
                            day.hash(&mut hasher);
                            count.hash(&mut hasher);
                        }
                        TaskListRow::Task { task, indent } => {
                            1u8.hash(&mut hasher);
                            task.id.hash(&mut hasher);
                            task.updated_at.hash(&mut hasher);
                            task.is_done.hash(&mut hasher);
                            indent.hash(&mut hasher);
                        }
                    }
                }
                hasher.finish()
            };
            let title = if nav == AppNav::Projects {
                s.active_project_id
                    .as_ref()
                    .and_then(|id| s.repo.get_project(id))
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| nav.label().to_string())
            } else if nav == AppNav::Tags {
                s.active_tag_id
                    .as_ref()
                    .and_then(|id| s.repo.get_tag(id))
                    .map(|t| format!("#{}", t.title))
                    .unwrap_or_else(|| "全部标签".into())
            } else {
                nav.label().to_string()
            };
            (title, list, list_rows, signature)
        });
        let rows = Rc::new(rows);
        let list_rows = Rc::new(list_rows);
        self.rows_cache = Some(TaskRowsCache {
            rev,
            today,
            nav,
            project_id,
            tag_id,
            title: title.clone(),
            rows: rows.clone(),
            list_rows: list_rows.clone(),
            signature,
        });
        (title, rows, list_rows)
    }
}
