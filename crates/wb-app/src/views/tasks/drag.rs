//! 任务页拖放排序。

use super::*;

impl TasksPane {
    /// 悬停落点只在真的变化时刷新：拖过每个像素都 notify 会把列表重绘打爆。
    pub(super) fn set_drag_hover(&mut self, target: &str, after: bool, cx: &mut Context<Self>) {
        if self
            .drag_hover
            .as_ref()
            .is_some_and(|(id, a)| id == target && *a == after)
        {
            return;
        }
        self.drag_hover = Some((target.to_string(), after));
        cx.notify();
    }

    /// 当前页根任务的 id，顺序与界面一致（子任务不参与拖拽排序）。
    pub(super) fn root_ids_in_view(&self) -> Vec<String> {
        self.rows_cache
            .as_ref()
            .map(|cache| {
                cache
                    .rows
                    .iter()
                    .filter(|(_, depth)| *depth == 0)
                    .map(|(task, _)| task.id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 看板某列的根任务：优先按 `board_order`，没拖过的按当前顺序排在后面。
    pub(super) fn lane_roots<'a>(&self, lane: &str, rows: &'a [(Task, usize)]) -> Vec<&'a Task> {
        let order = self.state.with(|s| s.repo.board_order(lane).to_vec());
        let mut roots: Vec<&Task> = rows
            .iter()
            .filter(|(_, depth)| *depth == 0)
            .map(|(task, _)| task)
            .filter(|task| lane_has_task(lane, task))
            .collect();
        sort_tasks_by_order(&mut roots, &order);
        roots
    }

    /// 当前页某列的根任务（拖拽落下时用同一口径重算整列顺序）。
    pub(super) fn lane_roots_in_view(&self, lane: &str) -> Vec<&Task> {
        match self.rows_cache.as_ref() {
            Some(cache) => self.lane_roots(lane, cache.rows.as_slice()),
            None => Vec::new(),
        }
    }

    /// 拖拽落下：把任务插到目标行上方 / 下方，写回今日顺序或看板列顺序。
    pub(super) fn drop_task(
        &mut self,
        drag: &TaskDrag,
        target_id: &str,
        target_lane: Option<&'static str>,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        self.drag_hover = None;
        if drag.id == target_id || drag.lane != target_lane {
            cx.notify();
            return;
        }
        match target_lane {
            None => {
                let mut ids = self.root_ids_in_view();
                if !move_id_in_order(&mut ids, &drag.id, target_id, after) {
                    cx.notify();
                    return;
                }
                self.state.with_mut(|s| s.repo.set_today_order(ids));
            }
            Some(lane) => {
                let mut ids: Vec<String> = self
                    .lane_roots_in_view(lane)
                    .into_iter()
                    .map(|task| task.id.clone())
                    .collect();
                if !move_id_in_order(&mut ids, &drag.id, target_id, after) {
                    cx.notify();
                    return;
                }
                self.state.with_mut(|s| s.repo.set_board_order(lane, ids));
            }
        }
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }
}
