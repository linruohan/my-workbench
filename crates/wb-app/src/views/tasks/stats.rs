//! 任务统计卡片与项目分布。

use super::*;

impl TasksPane {
    pub(super) fn render_stats_body(
        &self,
        stats: &TaskStats,
        radius: Pixels,
        muted: Hsla,
        border: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rate = stats.completion_rate * 100.0;
        let max_project = stats.by_project.iter().map(|(_, n)| *n).max().unwrap_or(1);
        // 只有统计页需要项目名，就别在列表 / 看板页每帧克隆一份。
        let projects = self.state.with(|s| s.repo.list_projects());
        let cards: Vec<_> = [
            ("未完成", stats.open.to_string(), false),
            ("已逾期", stats.overdue.to_string(), stats.overdue > 0),
            ("今日到期", stats.due_today.to_string(), false),
            ("未排期", stats.unscheduled.to_string(), false),
            ("今日完成", stats.done_today.to_string(), false),
            ("全部完成", stats.done_total.to_string(), false),
        ]
        .into_iter()
        .map(|(k, v, alert)| {
            v_flex()
                .w(px(148.))
                .gap_1()
                .p_3()
                .rounded(radius)
                .border_1()
                .border_color(if alert { cx.theme().danger } else { border })
                .bg(if alert {
                    cx.theme().danger.opacity(0.12)
                } else {
                    style::card(cx).opacity(0.7)
                })
                .child(div().text_xs().text_color(muted).child(k))
                .child(div().text_xl().font_bold().child(v))
                .into_any_element()
        })
        .collect();
        let project_rows: Vec<_> = stats
            .by_project
            .iter()
            .map(|(pid, n)| {
                let title = projects
                    .iter()
                    .find(|p| p.id == *pid)
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| pid.clone());
                let width = if max_project == 0 {
                    0.0
                } else {
                    *n as f32 / max_project as f32 * 100.0
                };
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .justify_between()
                            .text_sm()
                            .child(title)
                            .child(n.to_string()),
                    )
                    .child(Progress::new(SharedString::from(format!("proj-{pid}"))).value(width))
                    .into_any_element()
            })
            .collect();
        v_flex()
            .gap_3()
            .flex_1()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(radius)
                    .border_1()
                    .border_color(border)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().font_bold().child("完成率"))
                            .child(div().font_bold().child(format!("{rate:.0}%"))),
                    )
                    .child(Progress::new("task-completion").value(rate)),
            )
            .child(h_flex().gap_2().flex_wrap().children(cards))
            .child(div().font_bold().mt_1().child("项目分布"))
            .children(project_rows)
            .into_any_element()
    }
}
