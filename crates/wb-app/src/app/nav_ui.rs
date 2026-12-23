//! 把任务、工作区与会话同步到 Hadron 左栏。

use super::workspace::session_menu;
use super::*;

impl WorkbenchApp {
    pub(super) fn sync_workbench_nav(
        &mut self,
        nav: AppNav,
        today_count: usize,
        inbox_count: usize,
        account_name: &str,
        cx: &mut Context<Self>,
    ) {
        // Hadron 左栏导航。
        // 任务组：任务清单 + 项目列表（项目是任务的子项），末尾是「新建项目」。
        let active_project = self.state.with(|s| s.active_project_id.clone());
        let project_items: Vec<(String, String, bool)> = self
            .nav_cache
            .as_ref()
            .expect("nav cache")
            .projects
            .iter()
            .map(|(id, title)| {
                let active =
                    nav == AppNav::Projects && active_project.as_deref() == Some(id.as_str());
                (id.clone(), title.clone(), active)
            })
            .collect();
        let mut task_items = vec![
            WorkbenchNavItem::new("today", "今日", WorkbenchNavIcon::Today)
                .badge(today_count)
                .active(nav == AppNav::Today),
            WorkbenchNavItem::new("inbox", "收件箱", WorkbenchNavIcon::Inbox)
                .badge(inbox_count)
                .active(nav == AppNav::Inbox),
            WorkbenchNavItem::new("done", "已完成", WorkbenchNavIcon::Done)
                .active(nav == AppNav::Done),
            WorkbenchNavItem::new("planner", "计划", WorkbenchNavIcon::Planner)
                .active(nav == AppNav::Planner),
            WorkbenchNavItem::new("tags", "标签", WorkbenchNavIcon::Tags)
                .active(nav == AppNav::Tags),
        ];
        for (id, title, active) in project_items {
            task_items.push(
                WorkbenchNavItem::new(format!("project:{id}"), title, WorkbenchNavIcon::Project)
                    .active(active),
            );
        }
        task_items.push(WorkbenchNavItem::new(
            "new-project",
            "新建项目",
            WorkbenchNavIcon::NewProject,
        ));

        // 工作区列表：每个工作区一行；活动工作区下面把它的会话全部平铺成一行
        // （打开着的、没打开的、归档的都一样，归档行由组头按钮控制显隐）。
        let mut workspace_items = Vec::new();
        for (index, entry) in self.workspaces.iter().enumerate() {
            let is_active = index == self.active_workspace;
            let offline = entry.offline;
            let label = if offline {
                format!("{}（路径不可用）", entry.label)
            } else {
                entry.label.clone()
            };
            let mut row = WorkbenchNavItem::new(
                format!("workspace:{index}"),
                label,
                WorkbenchNavIcon::Project,
            )
            // 切到会话页时，高亮留给当前会话那一行。
            .active(is_active && nav != AppNav::Session)
            .muted(offline);
            // 不可达的工作区不提供「+」（会在这条路径上建目录/拉守护进程）。
            if !offline {
                // 划过工作区行时行尾出现「+」：在该工作区新开一个会话。
                row =
                    row.hover_action(format!("new-session:{index}"), WorkbenchNavIcon::NewProject);
            }
            workspace_items.push(row);
            if !is_active || offline {
                continue;
            }
            let open_ids: Vec<String> = self
                .open_sessions
                .iter()
                .filter(|session| session.belongs_to(index))
                .map(|session| session.session_id.clone())
                .collect();
            // 工作区默认会话（active）没有被打开时，仍给一个入口。
            if !open_ids.iter().any(|id| id == "active") {
                workspace_items.push(
                    WorkbenchNavItem::new(
                        format!("session:{index}:active"),
                        entry.active_label.clone(),
                        WorkbenchNavIcon::Session,
                    )
                    .indent(true)
                    .muted(true)
                    .menu(session_menu(index, "active", false, false)),
                );
            }
            // 已打开的会话：按会话池顺序排列，前台那个高亮。
            for (open_index, session) in self.open_sessions.iter().enumerate() {
                if !session.belongs_to(index) {
                    continue;
                }
                workspace_items.push(
                    WorkbenchNavItem::new(
                        format!("session:{index}:{}", session.session_id),
                        session.label.clone(),
                        WorkbenchNavIcon::Session,
                    )
                    .indent(true)
                    .active(nav == AppNav::Session && Some(open_index) == self.active_session)
                    .menu(session_menu(
                        index,
                        &session.session_id,
                        false,
                        true,
                    )),
                );
            }
            let archived_ids = entry.archived_snapshot();
            // 没打开、也没归档的会话：灰显，点一下就能打开。
            for session in &entry.sessions {
                if open_ids.contains(&session.id) || archived_ids.contains(&session.id) {
                    continue;
                }
                workspace_items.push(
                    WorkbenchNavItem::new(
                        format!("session:{index}:{}", session.id),
                        session.label.clone(),
                        WorkbenchNavIcon::Session,
                    )
                    .indent(true)
                    .muted(true)
                    .menu(session_menu(index, &session.id, false, false)),
                );
            }
            // 归档会话也直接平铺，灰显；「更多」菜单里显示「取消归档」。
            // 组头归档按钮切换是否显示这一组行。
            if entry.archived_open {
                for session in &entry.sessions {
                    if open_ids.contains(&session.id) || !archived_ids.contains(&session.id) {
                        continue;
                    }
                    workspace_items.push(
                        WorkbenchNavItem::new(
                            format!("session:{index}:{}", session.id),
                            session.label.clone(),
                            WorkbenchNavIcon::Session,
                        )
                        .indent(true)
                        .muted(true)
                        .menu(session_menu(
                            index,
                            &session.id,
                            true,
                            false,
                        )),
                    );
                }
            }
        }

        let nav_groups = vec![
            WorkbenchNavGroup::new("任务").items(task_items),
            // 无标题分组：知识库 / 定时任务与任务平级（会话入口已并入工作区）。
            WorkbenchNavGroup::new("").items(vec![
                WorkbenchNavItem::new("knowledge", "知识库", WorkbenchNavIcon::Knowledge)
                    .active(nav == AppNav::Knowledge),
                WorkbenchNavItem::new("timed", "定时任务", WorkbenchNavIcon::Timed)
                    .active(nav == AppNav::Timed),
            ]),
            // 工作区：一个目录即一个 hadron workspace，可切换并新增会话。
            // 组头的归档按钮在「+」左边：切换活动工作区归档会话的显示/隐藏。
            WorkbenchNavGroup::new("工作区")
                .items(workspace_items)
                .actions(vec![
                    (
                        "archive-toggle-active".to_string(),
                        WorkbenchNavIcon::Archive,
                    ),
                    ("add-workspace".to_string(), WorkbenchNavIcon::NewProject),
                ]),
        ];
        let nav_footer = WorkbenchNavItem::new(
            "settings",
            account_name.to_string(),
            WorkbenchNavIcon::Settings,
        )
        .active(nav == AppNav::Settings);
        self.host_chamber().update(cx, |chamber, _| {
            chamber.set_workbench_nav(nav_groups, Some(nav_footer))
        });
    }
}
