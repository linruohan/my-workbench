use super::task_form::TaskForm;
use crate::state::{AppNav, AppState};
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Selectable as _, *};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use wb_domain::{
    INBOX_PROJECT_ID, PLANNER_CALENDAR_COLUMNS, ReminderOptionId, SchedulePatch, Task, TaskStats,
    add_local_days, apply_schedule_patch, at_local_time, bucket_tasks_for_calendar,
    bucket_tasks_for_day_schedule, child_counts_by_parent, child_index, clear_plan_fields,
    compute_task_stats, create_task_draft, filter_tasks, format_deadline_chip, format_plan_chip,
    format_remind_chip, format_spent_label, group_tasks_by_plan_day, is_today_member,
    milliseconds_diff_to_remind_option, now_ms, parse_quick_capture, planner_day_columns,
    select_planner_tasks, select_today_tasks, settle_timer_segment, shift_remind_at, start_of_week,
    task_has_children, task_is_overdue, task_repeat_label, weekday_cn_short,
};

mod board;
mod cache;
mod calendar;
mod chrome;
mod dialogs;
mod drag;
mod list;
mod pane;
mod pane_actions;
mod pane_project;
mod query;
mod render;
mod schedule;
mod stats;
mod tag_list;
mod tags;
mod task_dialog;

/// 整页共用的「父任务 → (已完成子任务数, 子任务总数)」索引。
///
/// Key 是拥有所有权的 `String`：它和 `task_stats` 一起缓存在 `TasksPane` 里，
/// 每帧只借用，不再重新扫描任务表。
type ChildCounts = Rc<HashMap<String, (usize, usize)>>;

/// 列表模式下的一行：计划页的「某一天」组头，或一条任务。
///
/// 虚拟列表按扁平下标取行，所以分组也必须是行；这样计划页和普通列表可以
/// 共用同一个 `ListState`，不用为分组另写一套滚动逻辑。
#[derive(Clone)]
enum TaskListRow {
    Header {
        day: String,
        count: usize,
    },
    /// `Task` 本身很胖（约 400 字节）：几千行时整页 Vec 会多占上兆，
    /// 装箱后每行只多一次分配，换掉的是整页的大块内存。
    Task {
        task: Box<Task>,
        indent: usize,
    },
}

type TaskRows = Rc<Vec<(Task, usize)>>;
type ListRows = Rc<Vec<TaskListRow>>;
/// `filtered_tasks` 的返回：页标题、任务行、扁平列表行（同一份缓存）。
type FilteredRows = (String, TaskRows, ListRows);

/// 虚拟列表每一行渲染时需要的只读快照。
///
/// 行元素在布局阶段才生成，那时拿不到 `&mut TasksPane`，所以把这帧要用的
/// 选中态、计时态、标签与拖拽落点一次性打包，闭包里只做取值。
struct TaskListCtx {
    child_counts: ChildCounts,
    tag_index: Rc<HashMap<String, String>>,
    selected: Option<String>,
    timer: Option<String>,
    pending_delete: Option<String>,
    today: String,
    focus_mode: bool,
    drag_active: bool,
    drag_hover: Option<(String, bool)>,
    radius: Pixels,
    muted: Hsla,
    accent: Hsla,
}

/// 当前页筛选结果，键是同一次渲染里可能变化的全部输入：
/// 数据代次、导航、当前项目 / 标签、以及「今天」。
///
/// 命中时渲染只借用 `Rc`，不再每帧重新筛选、克隆整页任务。
struct TaskRowsCache {
    rev: u64,
    today: String,
    nav: AppNav,
    project_id: Option<String>,
    tag_id: Option<String>,
    title: String,
    rows: Rc<Vec<(Task, usize)>>,
    /// 与 `rows` 同源扁平化后的虚拟列表行，缓存键与 `rows` 完全一致。
    list_rows: Rc<Vec<TaskListRow>>,
    /// 行内容指纹（id / updated_at / 勾选 / 缩进）：行数不变但内容变了时触发
    /// `remeasure_items`，避免改完标题那一次滚动定位有行高误差。
    signature: u64,
}

/// 拖拽的任务。`lane` 为空表示今日列表（写 `today_order`），
/// 否则是看板列（写 `board_order`）。
#[derive(Clone)]
struct TaskDrag {
    id: String,
    lane: Option<&'static str>,
    title: SharedString,
}

/// 拖拽时跟随指针的小卡片。
struct TaskDragGhost {
    title: SharedString,
}

impl Render for TaskDragGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1p5()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(style::card(cx))
            .text_sm()
            .child(self.title.clone())
    }
}

/// 一行任务的拖拽能力：`lane` 是目标列，`hover` 标记当前悬停落点（是在上方还是下方）。
#[derive(Clone, Copy)]
struct TaskDragRow {
    lane: Option<&'static str>,
    hover: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectDialogKind {
    Create,
    Rename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum TasksMode {
    #[default]
    List,
    Board,
    Calendar,
    Schedule,
    Stats,
}

pub struct TasksPane {
    state: AppState,
    capture: Entity<InputState>,
    project_title: Entity<InputState>,
    project_title_id: Option<String>,
    task_query: Entity<InputState>,
    tag_title: Entity<InputState>,
    task_form: Entity<TaskForm>,
    task_dialog_open: bool,
    project_dialog_open: bool,
    project_dialog: Option<ProjectDialogKind>,
    mode: TasksMode,
    /// Day offset from today for the hourly schedule view.
    schedule_day_offset: i64,
    /// When confirm-before-delete is on, first click stores the id here.
    pending_delete_id: Option<String>,
    editing_tag_id: Option<String>,
    pending_delete_tag_id: Option<String>,
    task_cache_rev: u64,
    task_cache: Vec<Task>,
    /// 派生数据跟着 `task_cache_rev`（加上今天的日期）一起失效，
    /// 渲染时直接借用，不再每帧全量重算。
    task_derived_rev: u64,
    task_stats_today: String,
    task_stats: TaskStats,
    child_counts: ChildCounts,
    /// 任务 id → 预拼好的「#工作 #紧急」，同样按 revision 重算。
    tags_by_task: Rc<HashMap<String, String>>,
    /// 标签页：`(revision, 标签 + 计数)`。之前每次渲染都 `list_tags()` 克隆排序、
    /// 再为每个标签遍历整张 `task_tags`，标签页可见时每帧 O(标签 × 关系)。
    tag_count_cache: Option<(u64, Vec<(wb_domain::Tag, usize)>)>,
    rows_cache: Option<TaskRowsCache>,
    /// 列表 / 计划页共用的虚拟列表：只渲染视口内的行，不把整页行都构造成元素。
    list_state: gpui_kit::ListState,
    /// `list_state` 当前注册的行数，用来判断什么时候 `reset`。
    list_len: usize,
    /// 上次同步进 `list_state` 的行内容指纹：行数没变但内容变了时触发 remeasure。
    list_signature: u64,
    /// 上次滚动到可见的选中任务：选中变化（命令面板 / 通知跳转）时把它滚进视口，
    /// 同一选中不重复滚，用户手动滚动后也不会被拽回来。
    revealed_selection: Option<String>,
    /// 拖拽时的悬停落点：（目标行 id，插到它下面还是上面）。
    drag_hover: Option<(String, bool)>,
    _subs: Vec<Subscription>,
}

pub(in crate::views::tasks) use query::*;

#[cfg(test)]
mod tests {
    use super::remind_for_moved_clock;
    use wb_domain::create_task_draft;

    #[test]
    fn moved_clock_keeps_the_previous_lead() {
        let mut task = create_task_draft("写报告", None, None, Some(1));
        task.due_with_time = Some(1_000_000);
        task.remind_at = Some(1_000_000 - 5 * 60_000);
        assert_eq!(
            remind_for_moved_clock(&task, 2_000_000, Some(2_000_000)),
            Some(2_000_000 - 5 * 60_000)
        );
        task.remind_at = None;
        assert_eq!(remind_for_moved_clock(&task, 2_000_000, Some(1)), None);
        task.due_with_time = None;
        assert_eq!(remind_for_moved_clock(&task, 2_000_000, Some(9)), Some(9));
    }

    #[test]
    fn capture_fills_a_default_deadline_reminder() {
        use super::fill_capture_reminders;
        use wb_domain::parse_quick_capture;
        let mut parsed = parse_quick_capture("截止明天 15:00 交报告", 1_700_000_000_000, None);
        let due = parsed.deadline_with_time.unwrap();
        fill_capture_reminders(&mut parsed, |at| Some(at - 15 * 60_000));
        assert_eq!(parsed.deadline_remind_at, Some(due - 15 * 60_000));

        let mut explicit =
            parse_quick_capture("截止明天 15:00 交报告 提前10分钟", 1_700_000_000_000, None);
        fill_capture_reminders(&mut explicit, |at| Some(at - 15 * 60_000));
        assert_eq!(explicit.deadline_remind_at, Some(due - 10 * 60_000));
    }

    #[test]
    fn drag_reorder_moves_the_id_around_the_target() {
        use super::move_id_in_order;
        let mut ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert!(move_id_in_order(&mut ids, "a", "c", true));
        assert_eq!(ids, ["b", "c", "a"]);
        assert!(move_id_in_order(&mut ids, "a", "b", false));
        assert_eq!(ids, ["a", "b", "c"]);
        // 拖动的 id 不在列表里就什么都不动。
        assert!(!move_id_in_order(&mut ids, "missing", "b", false));
        assert_eq!(ids, ["a", "b", "c"]);
    }

    #[test]
    fn board_lanes_partition_roots_by_plan_and_done() {
        use super::lane_has_task;
        let mut planned = create_task_draft("有日程", None, None, None);
        planned.due_day = Some("2026-12-10".into());
        let backlog = create_task_draft("待排期", None, None, None);
        let mut done = create_task_draft("已完成", None, None, None);
        done.is_done = true;
        assert!(lane_has_task("active", &planned));
        assert!(lane_has_task("backlog", &backlog));
        assert!(lane_has_task("done", &done));
        assert!(!lane_has_task("active", &backlog));
        assert!(!lane_has_task("done", &planned));
        assert!(!lane_has_task("backlog", &done));
    }
}
