use super::task_form::TaskForm;
use crate::state::{AppNav, AppState};
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::input::{Input, InputEvent, InputState};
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

/// 看板列归属：`active` 有计划日/时刻，`backlog` 还没排期，`done` 已完成。
fn lane_has_task(lane: &str, task: &Task) -> bool {
    let planned = task.due_day.is_some() || task.due_with_time.is_some();
    match lane {
        "done" => task.is_done,
        "active" => !task.is_done && planned,
        _ => !task.is_done && !planned,
    }
}

/// 按手动顺序表排序，没出现在表里的按原顺序排在后面。
fn sort_tasks_by_order(tasks: &mut [&Task], order: &[String]) {
    if order.is_empty() {
        return;
    }
    let positions: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(idx, id)| (id.as_str(), idx))
        .collect();
    tasks.sort_by_key(|task| {
        positions
            .get(task.id.as_str())
            .copied()
            .unwrap_or(usize::MAX)
    });
}

/// 把 `drag_id` 挪到 `target_id` 前 / 后；两个 id 都在列表里才算成功。
fn move_id_in_order(ids: &mut Vec<String>, drag_id: &str, target_id: &str, after: bool) -> bool {
    let Some(from) = ids.iter().position(|id| id == drag_id) else {
        return false;
    };
    ids.remove(from);
    let Some(to) = ids.iter().position(|id| id == target_id) else {
        return false;
    };
    let at = if after { to + 1 } else { to };
    ids.insert(at, drag_id.to_string());
    true
}

fn task_matches_query(task: &Task, query: &str) -> bool {
    task.title.to_lowercase().contains(query) || task.notes.to_lowercase().contains(query)
}

fn filter_task_rows(tasks: &[(Task, usize)], query: &str) -> Vec<(Task, usize)> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return tasks.to_vec();
    }
    let mut out = Vec::new();
    let mut index = 0;
    while index < tasks.len() {
        if tasks[index].1 != 0 {
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < tasks.len() && tasks[end].1 > 0 {
            end += 1;
        }
        let root_hit = task_matches_query(&tasks[index].0, &query);
        if root_hit {
            out.extend(tasks[index..end].iter().cloned());
        } else {
            let children: Vec<_> = tasks[index + 1..end]
                .iter()
                .filter(|(task, _)| task_matches_query(task, &query))
                .cloned()
                .collect();
            if !children.is_empty() {
                out.push(tasks[index].clone());
                out.extend(children);
            }
        }
        index = end;
    }
    out
}

/// Keep an existing lead time when the clock moves. A task that already had a
/// time and no reminder stays quiet. A task with no clock yet uses the default.
fn remind_for_moved_clock(task: &Task, due_ms: i64, fallback: Option<i64>) -> Option<i64> {
    match (task.due_with_time, task.remind_at) {
        (Some(old_due), Some(old_at)) if old_due >= old_at => {
            let option = milliseconds_diff_to_remind_option(old_due - old_at);
            shift_remind_at(due_ms, option)
        }
        (Some(_), None) => None,
        _ => fallback,
    }
}

fn fill_capture_reminders(
    parsed: &mut wb_domain::QuickCaptureResult,
    default_at: impl Fn(i64) -> Option<i64>,
) {
    if parsed.remind_at.is_none()
        && let Some(due) = parsed.due_with_time
    {
        parsed.remind_at = default_at(due);
    }
    if parsed.deadline_remind_at.is_none()
        && parsed.remind_option == ReminderOptionId::None
        && let Some(due) = parsed.deadline_with_time
    {
        parsed.deadline_remind_at = default_at(due);
    }
}

fn default_remind_at(state: &AppState, due_ms: i64) -> Option<i64> {
    let raw = state.with(|s| s.prefs.general.default_remind.clone());
    ReminderOptionId::parse(&raw).and_then(|option| shift_remind_at(due_ms, option))
}

impl TasksPane {
    pub fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let capture = cx.new(|cx| {
            InputState::new(window, cx).placeholder("快速捕获：今天 写报告 #项目 提前10分钟")
        });
        let project_title =
            cx.new(|cx| InputState::new(window, cx).placeholder("项目名称，回车保存"));
        let task_query = cx.new(|cx| InputState::new(window, cx).placeholder("搜索任务"));
        let tag_title = cx.new(|cx| InputState::new(window, cx).placeholder("标签名称，回车保存"));
        let task_form = cx.new(|cx| TaskForm::new(state.clone(), window, cx));
        let mut this = Self {
            state,
            capture: capture.clone(),
            project_title: project_title.clone(),
            project_title_id: None,
            task_query: task_query.clone(),
            tag_title: tag_title.clone(),
            task_form,
            task_dialog_open: false,
            project_dialog_open: false,
            project_dialog: None,
            mode: TasksMode::List,
            schedule_day_offset: 0,
            pending_delete_id: None,
            editing_tag_id: None,
            pending_delete_tag_id: None,
            task_cache_rev: u64::MAX,
            task_cache: Vec::new(),
            task_derived_rev: u64::MAX,
            task_stats_today: String::new(),
            task_stats: TaskStats::default(),
            child_counts: Rc::new(HashMap::new()),
            tags_by_task: Rc::new(HashMap::new()),
            tag_count_cache: None,
            rows_cache: None,
            list_state: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(320.)),
            list_len: 0,
            list_signature: 0,
            revealed_selection: None,
            drag_hover: None,
            _subs: Vec::new(),
        };
        this._subs.push(
            cx.subscribe_in(&capture, window, |this, input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    if !text.trim().is_empty() {
                        this.submit_capture(&text, cx);
                        input.update(cx, |input, cx| {
                            input.set_value("", window, cx);
                        });
                    }
                }
            }),
        );
        this._subs.push(cx.subscribe_in(
            &project_title,
            window,
            |this, input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    if this.project_dialog.is_some() {
                        if this.commit_project_dialog(&text, cx) {
                            window.close_dialog(cx);
                        }
                    } else {
                        this.rename_active_project(&text, cx);
                    }
                }
            },
        ));
        this._subs
            .push(cx.subscribe_in(&task_query, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        this._subs.push(
            cx.subscribe_in(&tag_title, window, |this, _, event, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.commit_tag_edit(cx);
                }
            }),
        );
        this
    }

    fn submit_capture(&mut self, text: &str, cx: &mut Context<Self>) {
        let now = wb_domain::now_ms();
        let mut parsed = parse_quick_capture(text, now, None);
        let state = self.state.clone();
        fill_capture_reminders(&mut parsed, |due| default_remind_at(&state, due));
        self.state.with_mut(|s| {
            let mut project_id = parsed
                .project_id
                .clone()
                .unwrap_or_else(|| INBOX_PROJECT_ID.to_string());
            if let Some(ref title) = parsed.project_title {
                if let Some(existing) = s
                    .repo
                    .list_projects()
                    .into_iter()
                    .find(|p| p.title == *title)
                {
                    project_id = existing.id;
                } else {
                    project_id = s.repo.create_project(title).id;
                }
            }
            let mut task = s.repo.create_task(&parsed.title, Some(&project_id));
            apply_schedule_patch(
                &mut task,
                &SchedulePatch {
                    due_day: Some(parsed.due_day),
                    due_with_time: Some(parsed.due_with_time),
                    deadline_day: Some(parsed.deadline_day),
                    deadline_with_time: Some(parsed.deadline_with_time),
                    remind_at: Some(parsed.remind_at),
                    deadline_remind_at: Some(parsed.deadline_remind_at),
                },
            );
            s.repo.upsert_task(task);
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    fn toggle_done(&mut self, id: &str, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if let Some(t) = s.repo.get_task(id).cloned() {
                if t.is_done {
                    s.repo.incomplete_task(id);
                } else {
                    s.repo.complete_task(id);
                }
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    pub fn open_project_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_title
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.project_dialog = Some(ProjectDialogKind::Create);
        self.present_project_dialog(window, cx);
    }

    fn open_rename_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.state.with(|s| {
            s.active_project_id
                .as_ref()
                .and_then(|id| s.repo.list_projects().into_iter().find(|p| &p.id == id))
                .map(|p| p.title)
                .unwrap_or_default()
        });
        self.project_title
            .update(cx, |input, cx| input.set_value(title, window, cx));
        self.project_dialog = Some(ProjectDialogKind::Rename);
        self.present_project_dialog(window, cx);
    }

    fn present_project_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project_dialog_open {
            return;
        }
        self.project_dialog_open = true;
        let kind = self.project_dialog.unwrap_or(ProjectDialogKind::Create);
        let title_input = self.project_title.clone();
        let pane = cx.weak_entity();
        let focus_once = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            if focus_once.replace(false) {
                title_input.update(cx, |input, cx| input.focus(window, cx));
            }
            let heading = if kind == ProjectDialogKind::Rename {
                "重命名项目"
            } else {
                "新建项目"
            };
            let confirm = if kind == ProjectDialogKind::Rename {
                "保存"
            } else {
                "创建"
            };
            let save_pane = pane.clone();
            let cancel_pane = pane.clone();
            let input = title_input.clone();
            dialog
                .title(heading)
                .w(px(420.))
                .on_cancel({
                    let cancel_pane = cancel_pane.clone();
                    move |_, _, cx| {
                        cancel_pane
                            .update(cx, |pane, cx| {
                                pane.project_dialog = None;
                                pane.project_dialog_open = false;
                                cx.notify();
                            })
                            .ok();
                        true
                    }
                })
                .child(
                    div()
                        .w_full()
                        .px_4()
                        .pb_2()
                        .child(Input::new(&input).w_full()),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .pb_2()
                        .child(
                            Button::new("cancel-project-dialog")
                                .small()
                                .label("取消")
                                .on_click({
                                    let cancel_pane = cancel_pane.clone();
                                    move |_, window, cx| {
                                        cancel_pane
                                            .update(cx, |pane, cx| {
                                                pane.project_dialog = None;
                                                pane.project_dialog_open = false;
                                                cx.notify();
                                            })
                                            .ok();
                                        window.close_dialog(cx);
                                    }
                                }),
                        )
                        .child(
                            Button::new("save-project-dialog")
                                .small()
                                .primary()
                                .label(confirm)
                                .on_click({
                                    let input = input.clone();
                                    move |_, window, cx| {
                                        let text = input.read(cx).value().to_string();
                                        let saved = save_pane
                                            .update(cx, |pane, cx| {
                                                pane.commit_project_dialog(&text, cx)
                                            })
                                            .unwrap_or(false);
                                        if saved {
                                            window.close_dialog(cx);
                                        }
                                    }
                                }),
                        ),
                )
        });
    }

    fn commit_project_dialog(&mut self, title: &str, cx: &mut Context<Self>) -> bool {
        let title = title.trim();
        if title.is_empty() {
            return false;
        }
        let kind = self.project_dialog.take();
        self.project_dialog_open = false;
        match kind {
            Some(ProjectDialogKind::Create) => {
                self.state.with_mut(|s| {
                    let project = s.repo.create_project(title);
                    s.nav = AppNav::Projects;
                    s.active_project_id = Some(project.id);
                    s.active_tag_id = None;
                });
                self.state.persist_if_dirty();
                cx.notify();
                true
            }
            Some(ProjectDialogKind::Rename) => {
                self.rename_active_project(title, cx);
                true
            }
            None => false,
        }
    }

    fn confirm_delete_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (pid, title) = self.state.with(|s| {
            let pid = s.active_project_id.clone();
            let title = pid
                .as_ref()
                .and_then(|id| s.repo.list_projects().into_iter().find(|p| &p.id == id))
                .map(|project| project.title)
                .unwrap_or_default();
            (pid, title)
        });
        let Some(pid) = pid else {
            return;
        };
        if pid == INBOX_PROJECT_ID {
            return;
        }
        let pane = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let cancel_pane = pane.clone();
            let delete_pane = pane.clone();
            let pid = pid.clone();
            dialog
                .title("删除项目")
                .w(px(420.))
                .child(
                    div()
                        .px_4()
                        .pb_2()
                        .text_sm()
                        .child(format!("删除「{title}」以及其中的任务？此操作不能撤销。")),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .pb_2()
                        .child(
                            Button::new("cancel-delete-project")
                                .small()
                                .label("取消")
                                .on_click(move |_, window, cx| {
                                    let _ = &cancel_pane;
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-delete-project")
                                .small()
                                .danger()
                                .label("删除")
                                .on_click(move |_, window, cx| {
                                    delete_pane
                                        .update(cx, |pane, cx| pane.delete_project(&pid, cx))
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        ),
                )
        });
    }

    fn delete_project(&mut self, id: &str, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if s.repo.delete_project(id) && s.active_project_id.as_deref() == Some(id) {
                s.active_project_id = None;
                s.nav = AppNav::Inbox;
                s.selected_task_id = None;
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    pub fn open_task_dialog(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project_id = self.state.with(|s| {
            s.active_project_id
                .clone()
                .filter(|id| id != INBOX_PROJECT_ID)
                .unwrap_or_else(|| INBOX_PROJECT_ID.to_string())
        });
        self.task_form.update(cx, |form, cx| match &id {
            Some(id) => form.load_existing(id, window, cx),
            None => form.load_new(&project_id, window, cx),
        });
        self.present_task_dialog(window, cx);
    }

    fn present_task_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.task_dialog_open {
            cx.notify();
            return;
        }
        self.task_dialog_open = true;
        let form = self.task_form.clone();
        let pane = cx.weak_entity();
        let focus_once = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            if focus_once.replace(false) {
                form.update(cx, |form, cx| form.focus_title(window, cx));
            }
            let editing = form.read(cx).is_editing();
            let subtitle = form.read(cx).subtitle(cx);
            let muted = cx.theme().muted_foreground;
            let save_form = form.clone();
            let delete_form = form.clone();
            let copy_form = form.clone();
            let save_pane = pane.clone();
            let close_pane = pane.clone();
            dialog
                .title(
                    v_flex()
                        .gap_0p5()
                        .child(if editing {
                            "编辑任务"
                        } else {
                            "新建任务"
                        })
                        .child(div().text_xs().text_color(muted).child(subtitle)),
                )
                .w(px(720.))
                .on_cancel({
                    let close_pane = close_pane.clone();
                    move |_, _, cx| {
                        close_pane
                            .update(cx, |pane, cx| {
                                pane.task_dialog_open = false;
                                cx.notify();
                            })
                            .ok();
                        true
                    }
                })
                .child(form.clone())
                .footer(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .pb_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("delete-task-dialog")
                                        .small()
                                        .label("删除")
                                        .on_click({
                                            let delete_form = delete_form.clone();
                                            let close_pane = close_pane.clone();
                                            move |_, window, cx| {
                                                let _ = delete_form
                                                    .update(cx, |form, cx| form.delete(cx));
                                                close_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.task_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                )
                                .child(
                                    Button::new("copy-task-dialog")
                                        .small()
                                        .label("复制")
                                        .on_click({
                                            let copy_form = copy_form.clone();
                                            let save_pane = save_pane.clone();
                                            move |_, _, cx| {
                                                let copied = copy_form
                                                    .update(cx, |form, cx| form.duplicate(cx));
                                                if copied {
                                                    save_pane.update(cx, |_, cx| cx.notify()).ok();
                                                }
                                            }
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("cancel-task-dialog")
                                        .small()
                                        .label("取消")
                                        .on_click({
                                            let close_pane = close_pane.clone();
                                            move |_, window, cx| {
                                                close_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.task_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                )
                                .child(
                                    Button::new("save-task-dialog")
                                        .small()
                                        .primary()
                                        .label("保存")
                                        .on_click(move |_, window, cx| {
                                            let saved =
                                                save_form.update(cx, |form, cx| form.save(cx));
                                            if saved {
                                                save_pane
                                                    .update(cx, |pane, cx| {
                                                        pane.task_dialog_open = false;
                                                        cx.notify();
                                                    })
                                                    .ok();
                                                window.close_dialog(cx);
                                            }
                                        }),
                                ),
                        ),
                )
        });
    }

    fn schedule_day(&mut self, id: &str, day: Option<String>, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            if let Some(mut task) = s.repo.get_task(id).cloned() {
                if day.is_none() {
                    clear_plan_fields(&mut task);
                } else {
                    apply_schedule_patch(
                        &mut task,
                        &SchedulePatch {
                            due_day: Some(day),
                            due_with_time: Some(None),
                            deadline_day: None,
                            deadline_with_time: None,
                            remind_at: Some(None),
                            deadline_remind_at: None,
                        },
                    );
                }
                s.repo.upsert_task(task);
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    fn schedule_selected_at_hour(&mut self, day: &str, hour: u32, cx: &mut Context<Self>) {
        let Some(id) = self.state.with(|s| s.selected_task_id.clone()) else {
            return;
        };
        let Some(ms) = at_local_time(day, hour, 0) else {
            return;
        };
        let fallback = default_remind_at(&self.state, ms);
        self.state.with_mut(|s| {
            if let Some(mut task) = s.repo.get_task(&id).cloned() {
                let remind_at = remind_for_moved_clock(&task, ms, fallback);
                apply_schedule_patch(
                    &mut task,
                    &SchedulePatch {
                        due_day: Some(None),
                        due_with_time: Some(Some(ms)),
                        deadline_day: None,
                        deadline_with_time: None,
                        remind_at: Some(remind_at),
                        deadline_remind_at: None,
                    },
                );
                s.repo.upsert_task(task);
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    fn schedule_view_day(&self) -> String {
        let today = self.state.today();
        add_local_days(&today, self.schedule_day_offset).unwrap_or(today)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_schedule_body(
        &self,
        tasks: &[(Task, usize)],
        today: &str,
        selected_id: &Option<String>,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        border: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let day = self.schedule_view_day();
        let is_today = day == today;
        let weekday = weekday_cn_short(&day);
        let roots: Vec<Task> = tasks
            .iter()
            .filter(|(_, d)| *d == 0)
            .map(|(t, _)| t.clone())
            .collect();
        let pool: Vec<Task> = if roots
            .iter()
            .any(|t| t.due_day.is_some() || t.due_with_time.is_some())
        {
            roots
        } else {
            select_planner_tasks(&self.task_cache)
                .into_iter()
                .filter(|t| t.parent_id.is_none())
                .cloned()
                .collect()
        };
        let (all_day, hours) = bucket_tasks_for_day_schedule(&pool, &day);
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(
            v_flex()
                .gap_1()
                .p_2()
                .rounded(radius)
                .border_1()
                .border_color(border)
                .child(
                    div()
                        .text_xs()
                        .font_bold()
                        .text_color(muted)
                        .child(format!("全天 · {}", all_day.len())),
                )
                .children(all_day.into_iter().map(|task| {
                    let selected = selected_id.as_deref() == Some(task.id.as_str());
                    Self::render_calendar_chip(
                        task,
                        entity.clone(),
                        radius,
                        muted,
                        accent,
                        border,
                        selected,
                    )
                    .into_any_element()
                }))
                .into_any_element(),
        );
        for (hour, hour_tasks) in hours {
            let label = format!("{hour:02}:00");
            let chips: Vec<_> = hour_tasks
                .into_iter()
                .map(|task| {
                    let selected = selected_id.as_deref() == Some(task.id.as_str());
                    Self::render_calendar_chip(
                        task,
                        entity.clone(),
                        radius,
                        muted,
                        accent,
                        border,
                        selected,
                    )
                    .into_any_element()
                })
                .collect();
            let count = chips.len();
            let day_for_click = day.clone();
            rows.push(
                h_flex()
                    .id(SharedString::from(format!("sched-h-{hour}")))
                    .w_full()
                    .gap_2()
                    .items_start()
                    .p_2()
                    .rounded(radius)
                    .border_1()
                    .border_color(border)
                    .hover(|s| s.bg(accent.opacity(0.25)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.schedule_selected_at_hour(&day_for_click, hour, cx);
                    }))
                    .child(
                        div()
                            .w(px(56.))
                            .text_xs()
                            .font_bold()
                            .text_color(muted)
                            .child(label),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .when(count == 0, |col| {
                                col.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .child("点击：把选中任务排到此时刻"),
                                )
                            })
                            .children(chips),
                    )
                    .into_any_element(),
            );
        }
        let day_label = if is_today {
            format!("今天 · 周{weekday} · {day}")
        } else {
            format!("周{weekday} · {day}")
        };
        v_flex()
            .gap_2()
            .flex_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Button::new("sched-prev").xsmall().label("前一天").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.schedule_day_offset -= 1;
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("sched-today")
                            .xsmall()
                            .label("今天")
                            .selected(is_today)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.schedule_day_offset = 0;
                                cx.notify();
                            })),
                    )
                    .child(Button::new("sched-next").xsmall().label("后一天").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.schedule_day_offset += 1;
                            cx.notify();
                        }),
                    ))
                    .child(div().text_sm().font_bold().child(day_label))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("06:00–22:00 · 先选任务再点时刻"),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .flex_1()
                    .overflow_y_scrollbar()
                    .children(rows),
            )
            .into_any_element()
    }

    fn archive_active_project(&mut self, cx: &mut Context<Self>) {
        let pid = self.state.with(|s| s.active_project_id.clone());
        let Some(pid) = pid else {
            return;
        };
        self.state.with_mut(|s| {
            s.repo.set_project_archived(&pid, true);
            s.active_project_id = None;
            s.nav = AppNav::Inbox;
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    fn rename_active_project(&mut self, title: &str, cx: &mut Context<Self>) {
        let pid = self.state.with(|s| s.active_project_id.clone());
        let Some(pid) = pid else {
            return;
        };
        if title.trim().is_empty() {
            return;
        }
        self.state.with_mut(|s| {
            s.repo.rename_project(&pid, title);
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    fn sync_project_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (pid, title) = self.state.with(|s| {
            let pid = s.active_project_id.clone();
            let title = pid
                .as_ref()
                .and_then(|id| s.repo.list_projects().into_iter().find(|p| &p.id == id))
                .map(|p| p.title)
                .unwrap_or_default();
            (pid, title)
        });
        if pid == self.project_title_id {
            return;
        }
        self.project_title_id = pid;
        self.project_title.update(cx, |input, cx| {
            input.set_value(title, window, cx);
        });
    }

    fn delete_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let confirm = self.state.with(|s| s.prefs.general.confirm_before_delete);
        if confirm && self.pending_delete_id.as_deref() != Some(id) {
            self.pending_delete_id = Some(id.to_string());
            cx.notify();
            return;
        }
        self.pending_delete_id = None;
        self.state.with_mut(|s| {
            s.repo.delete_task(id);
            if s.selected_task_id.as_deref() == Some(id) {
                s.selected_task_id = None;
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    /// Board lanes: 0 = planned, 1 = unscheduled, 2 = done.
    fn place_in_lane(&mut self, id: &str, lane: u8, cx: &mut Context<Self>) {
        let today = self.state.today();
        self.state.with_mut(|s| match lane {
            2 => {
                s.repo.complete_task(id);
            }
            1 => {
                if s.repo.get_task(id).is_some_and(|task| task.is_done) {
                    s.repo.incomplete_task(id);
                }
                if let Some(mut task) = s.repo.get_task(id).cloned() {
                    clear_plan_fields(&mut task);
                    s.repo.upsert_task(task);
                }
            }
            _ => {
                if s.repo.get_task(id).is_some_and(|task| task.is_done) {
                    s.repo.incomplete_task(id);
                }
                if let Some(mut task) = s.repo.get_task(id).cloned() {
                    if task.due_day.is_none() && task.due_with_time.is_none() {
                        apply_schedule_patch(
                            &mut task,
                            &SchedulePatch {
                                due_day: Some(Some(today)),
                                due_with_time: Some(None),
                                deadline_day: None,
                                deadline_with_time: None,
                                remind_at: None,
                                deadline_remind_at: None,
                            },
                        );
                        s.repo.upsert_task(task);
                    }
                }
            }
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    fn toggle_timer(&mut self, id: &str, cx: &mut Context<Self>) {
        let today = self.state.today();
        let now = now_ms();
        self.ensure_task_cache();
        let blocked = self.state.with(|s| {
            let timing_this = s.active_timer.as_ref().is_some_and(|(tid, _)| tid == id);
            !timing_this && task_has_children(&self.task_cache, id)
        });
        if blocked {
            return;
        }
        self.state.with_mut(|s| {
            if let Some((tid, started)) = s.active_timer.take() {
                if let Some(mut task) = s.repo.get_task(&tid).cloned() {
                    settle_timer_segment(&mut task, &today, now - started, now);
                    s.repo.upsert_task(task);
                }
                if tid == id {
                    return;
                }
            }
            s.active_timer = Some((id.to_string(), now));
            s.selected_task_id = Some(id.to_string());
        });
        self.state.persist_if_dirty();
        self.state.remember_session();
        cx.notify();
    }

    fn add_subtask(&mut self, parent_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let child_id = self.state.with_mut(|s| {
            let parent = s.repo.get_task(parent_id).cloned()?;
            let child =
                create_task_draft("子任务", Some(&parent.project_id), Some(parent_id), None);
            let id = child.id.clone();
            s.repo.upsert_task(child);
            s.selected_task_id = Some(id.clone());
            Some(id)
        });
        self.state.persist_if_dirty();
        if let Some(id) = child_id {
            self.open_task_dialog(Some(id), window, cx);
        }
        cx.notify();
    }

    fn select_task(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_delete_id.as_deref() != Some(id) {
            self.pending_delete_id = None;
        }
        self.state
            .with_mut(|s| s.selected_task_id = Some(id.to_string()));
        self.state.remember_session();
        self.open_task_dialog(Some(id.to_string()), window, cx);
        cx.notify();
    }

    fn ensure_task_cache(&mut self) {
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
    fn sync_list_len(&mut self, len: usize) {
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

    fn filtered_tasks(&mut self) -> FilteredRows {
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

    /// 悬停落点只在真的变化时刷新：拖过每个像素都 notify 会把列表重绘打爆。
    fn set_drag_hover(&mut self, target: &str, after: bool, cx: &mut Context<Self>) {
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
    fn root_ids_in_view(&self) -> Vec<String> {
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
    fn lane_roots<'a>(&self, lane: &str, rows: &'a [(Task, usize)]) -> Vec<&'a Task> {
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
    fn lane_roots_in_view(&self, lane: &str) -> Vec<&Task> {
        match self.rows_cache.as_ref() {
            Some(cache) => self.lane_roots(lane, cache.rows.as_slice()),
            None => Vec::new(),
        }
    }

    /// 拖拽落下：把任务插到目标行上方 / 下方，写回今日顺序或看板列顺序。
    fn drop_task(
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
        self.state.persist_if_dirty();
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn render_task_row(
        task: &Task,
        child_counts: &ChildCounts,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        today: &str,
        selected: bool,
        indent: usize,
        timing: bool,
        tag_label: String,
        pending_delete: bool,
        focus_mode: bool,
        drag: Option<TaskDragRow>,
    ) -> impl IntoElement {
        let id = task.id.clone();
        let done = task.is_done;
        let title = task.title.clone();
        let is_root = task.parent_id.is_none();
        // 子任务进度由整页预计算的索引取出，不再逐行扫描全部任务。
        let (child_done, child_total) = child_counts.get(id.as_str()).copied().unwrap_or((0, 0));
        let overdue = task_is_overdue(task, today);
        let plan = format_plan_chip(task, today).unwrap_or_default();
        let deadline = format_deadline_chip(task, today).unwrap_or_default();
        let remind = format_remind_chip(task, today).unwrap_or_default();
        let spent = format_spent_label(task.time_spent);
        let repeat = {
            let label = task_repeat_label(task);
            if label == "不重复" {
                String::new()
            } else if task.completion_log.is_empty() {
                label
            } else {
                format!("{label} · 已做 {} 次", task.completion_log.len())
            }
        };
        let has_notes = !task.notes.trim().is_empty();
        let show_meta = !focus_mode || selected;
        let show_actions = selected || pending_delete;
        let row = h_flex()
            .id(SharedString::from(format!("task-{}", id)))
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .py_1p5()
            .pl(px(8. + indent as f32 * 18.))
            .rounded(radius)
            .when(selected, |row| row.bg(accent.opacity(0.45)))
            .when(!selected && overdue, |row| row.bg(accent.opacity(0.12)))
            .hover(move |s| s.bg(accent.opacity(0.28)))
            .child(
                Button::new(SharedString::from(format!("done-{id}")))
                    .ghost()
                    .xsmall()
                    .label(if done { "☑" } else { "☐" })
                    .on_click({
                        let id = id.clone();
                        let entity = entity.clone();
                        move |_, _, app| {
                            if let Some(entity) = entity.upgrade() {
                                entity.update(app, |this, cx| {
                                    this.toggle_done(&id, cx);
                                });
                            }
                        }
                    }),
            )
            .child(
                v_flex()
                    .id(SharedString::from(format!("sel-{id}")))
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_hidden()
                    .cursor_pointer()
                    .when(done, |d| d.text_color(muted))
                    .child(div().when(done, |title| title.line_through()).child(title))
                    .when(show_meta, |col| {
                        col.child(
                            h_flex()
                                .gap_1()
                                .flex_wrap()
                                .items_center()
                                .when(overdue, |row| {
                                    row.child(Tag::danger().xsmall().child("逾期"))
                                })
                                .when(!plan.is_empty(), |row| {
                                    row.child(Tag::secondary().xsmall().outline().child(plan))
                                })
                                .when(!deadline.is_empty(), |row| {
                                    row.child(Tag::warning().xsmall().outline().child(deadline))
                                })
                                .when(!remind.is_empty(), |row| {
                                    row.child(Tag::info().xsmall().outline().child(remind))
                                })
                                .when(!repeat.is_empty(), |row| {
                                    row.child(Tag::secondary().xsmall().child(repeat))
                                })
                                .when(child_total > 0, |row| {
                                    row.child(
                                        Tag::secondary()
                                            .xsmall()
                                            .child(format!("子任务 {child_done}/{child_total}")),
                                    )
                                })
                                .when(!spent.is_empty(), |row| {
                                    row.child(Tag::secondary().xsmall().outline().child(spent))
                                })
                                .when(timing, |row| {
                                    row.child(Tag::warning().xsmall().child("计时中"))
                                })
                                .when(has_notes, |row| {
                                    row.child(Tag::secondary().xsmall().outline().child("备注"))
                                })
                                .when(!tag_label.is_empty(), |row| {
                                    row.child(Tag::info().xsmall().outline().child(tag_label))
                                }),
                        )
                    })
                    .on_click({
                        let id = id.clone();
                        let entity = entity.clone();
                        move |_, window, cx| {
                            cx.stop_propagation();
                            if let Some(e) = entity.upgrade() {
                                e.update(cx, |this, cx| this.select_task(&id, window, cx));
                            }
                        }
                    }),
            )
            .when(show_actions && !done, |row| {
                row.when(child_total == 0, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("timer-{id}")))
                            .xsmall()
                            .ghost()
                            .label(if timing { "停止" } else { "计时" })
                            .on_click({
                                let id = id.clone();
                                let entity = entity.clone();
                                move |_, _, app| {
                                    if let Some(e) = entity.upgrade() {
                                        e.update(app, |this, cx| this.toggle_timer(&id, cx));
                                    }
                                }
                            }),
                    )
                })
                .when(is_root, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("sub-{id}")))
                            .xsmall()
                            .ghost()
                            .label("子任务")
                            .on_click({
                                let id = id.clone();
                                let entity = entity.clone();
                                move |_, window, app| {
                                    if let Some(e) = entity.upgrade() {
                                        e.update(app, |this, cx| {
                                            this.add_subtask(&id, window, cx);
                                        });
                                    }
                                }
                            }),
                    )
                })
            })
            .when(show_actions, |row| {
                row.child(
                    Button::new(SharedString::from(format!("del-{id}")))
                        .xsmall()
                        .ghost()
                        .danger()
                        .label(if pending_delete {
                            "确认删除"
                        } else {
                            "删除"
                        })
                        .on_click({
                            let id = id.clone();
                            let entity = entity.clone();
                            move |_, _, app| {
                                if let Some(e) = entity.upgrade() {
                                    e.update(app, |this, cx| this.delete_task(&id, cx));
                                }
                            }
                        }),
                )
            });
        let Some(spec) = drag else {
            return row;
        };
        // 拖拽：起始时按任务算，落下时只改顺序（看板列 / 今日列表）。
        let lane = spec.lane;
        let drag_title: SharedString = task.title.clone().into();
        let start_entity = entity.clone();
        let move_entity = entity.clone();
        let move_id = id.clone();
        let drop_entity = entity.clone();
        let drop_id = id.clone();
        row.when(spec.hover == Some(false), |row| {
            row.border_t_1().border_color(accent)
        })
        .when(spec.hover == Some(true), |row| {
            row.border_b_1().border_color(accent)
        })
        .on_drag(
            TaskDrag {
                id: id.clone(),
                lane,
                title: drag_title,
            },
            move |drag, _, _, app| {
                // 上一次拖拽的落点可能还留着，开始新拖拽时先清掉。
                if let Some(e) = start_entity.upgrade() {
                    e.update(app, |this, cx| {
                        if this.drag_hover.take().is_some() {
                            cx.notify();
                        }
                    });
                }
                app.new(|_| TaskDragGhost {
                    title: drag.title.clone(),
                })
            },
        )
        .on_drag_move::<TaskDrag>(move |event, _, app| {
            if !event.bounds.contains(&event.event.position) {
                return;
            }
            // 指针过中线就插到下面，否则插到上面。
            let after = event.event.position.y > event.bounds.center().y;
            if let Some(e) = move_entity.upgrade() {
                e.update(app, |this, cx| this.set_drag_hover(&move_id, after, cx));
            }
        })
        .on_drop::<TaskDrag>(move |drag, _, app| {
            if let Some(e) = drop_entity.upgrade() {
                e.update(app, |this, cx| {
                    let after = this
                        .drag_hover
                        .as_ref()
                        .is_some_and(|(id, after)| id == &drop_id && *after);
                    this.drop_task(drag, &drop_id, lane, after, cx);
                });
            }
        })
    }

    pub fn focus_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.with(|s| s.nav) == AppNav::Tags {
            return;
        }
        self.capture.focus_handle(cx).focus(window, cx);
    }

    fn begin_tag_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.state.with(|s| {
            s.repo
                .list_tags()
                .into_iter()
                .find(|tag| tag.id == id)
                .map(|tag| tag.title)
                .unwrap_or_default()
        });
        self.editing_tag_id = Some(id.to_string());
        self.pending_delete_tag_id = None;
        self.tag_title.update(cx, |input, cx| {
            input.set_value(title, window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn commit_tag_edit(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing_tag_id.clone() else {
            return;
        };
        let title = self.tag_title.read(cx).value().to_string();
        let saved = self
            .state
            .with_mut(|s| s.repo.rename_tag(&id, title.trim()));
        if saved {
            self.editing_tag_id = None;
            self.state.persist_if_dirty();
        }
        cx.notify();
    }

    fn delete_tag(&mut self, id: &str, cx: &mut Context<Self>) {
        let confirm = self.state.with(|s| s.prefs.general.confirm_before_delete);
        if confirm && self.pending_delete_tag_id.as_deref() != Some(id) {
            self.pending_delete_tag_id = Some(id.to_string());
            cx.notify();
            return;
        }
        self.pending_delete_tag_id = None;
        if self.editing_tag_id.as_deref() == Some(id) {
            self.editing_tag_id = None;
        }
        self.state.with_mut(|s| {
            s.repo.delete_tag(id);
        });
        self.state.persist_if_dirty();
        cx.notify();
    }

    fn render_tag_list(
        &mut self,
        radius: Pixels,
        muted: Hsla,
        border: Hsla,
        accent: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rev = self.state.with(|s| s.repo.data_revision());
        let cache_stale = self
            .tag_count_cache
            .as_ref()
            .is_none_or(|(cache_rev, _)| *cache_rev != rev);
        if cache_stale {
            let cache = self.state.with(|s| {
                s.repo
                    .list_tags()
                    .into_iter()
                    .map(|tag| {
                        let count = s.repo.count_tasks_for_tag(&tag.id);
                        (tag, count)
                    })
                    .collect::<Vec<_>>()
            });
            self.tag_count_cache = Some((rev, cache));
        }
        let tags = self
            .tag_count_cache
            .as_ref()
            .map(|(_, rows)| rows.clone())
            .unwrap_or_default();
        if tags.is_empty() {
            return Empty::new()
                .header(
                    EmptyHeader::new()
                        .title(EmptyTitle::new().child("还没有标签"))
                        .description(
                            EmptyDescription::new().child("在任务详情里添加标签后，会出现在这里。"),
                        ),
                )
                .into_any_element();
        }
        let editing = self.editing_tag_id.clone();
        let pending = self.pending_delete_tag_id.clone();
        let rows = tags.into_iter().map(|(tag, count)| {
            let id = tag.id;
            let title = tag.title;
            let editing_this = editing.as_deref() == Some(id.as_str());
            let pending_delete = pending.as_deref() == Some(id.as_str());
            h_flex()
                .id(SharedString::from(format!("tag-row-{id}")))
                .w_full()
                .items_center()
                .gap_2()
                .px_2()
                .py_1p5()
                .rounded(radius)
                .border_1()
                .border_color(border)
                .hover(move |row| row.bg(accent.opacity(0.18)))
                .child(if editing_this {
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.tag_title).small())
                        .into_any_element()
                } else {
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().truncate().child(format!("#{title}")))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("{count} 个任务")),
                        )
                        .into_any_element()
                })
                .child(if editing_this {
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new(SharedString::from(format!("tag-save-{id}")))
                                .xsmall()
                                .primary()
                                .label("保存")
                                .on_click(cx.listener(|this, _, _, cx| this.commit_tag_edit(cx))),
                        )
                        .child(
                            Button::new(SharedString::from(format!("tag-cancel-{id}")))
                                .xsmall()
                                .ghost()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editing_tag_id = None;
                                    cx.notify();
                                })),
                        )
                        .into_any_element()
                } else {
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new(SharedString::from(format!("tag-edit-{id}")))
                                .xsmall()
                                .ghost()
                                .label("编辑")
                                .on_click({
                                    let id = id.clone();
                                    cx.listener(move |this, _, window, cx| {
                                        this.begin_tag_edit(&id, window, cx);
                                    })
                                }),
                        )
                        .child(
                            Button::new(SharedString::from(format!("tag-del-{id}")))
                                .xsmall()
                                .ghost()
                                .danger()
                                .label(if pending_delete {
                                    "确认删除"
                                } else {
                                    "删除"
                                })
                                .on_click({
                                    let id = id.clone();
                                    cx.listener(move |this, _, _, cx| this.delete_tag(&id, cx))
                                }),
                        )
                        .into_any_element()
                })
        });
        v_flex()
            .gap_1()
            .flex_1()
            .overflow_y_scrollbar()
            .children(rows)
            .into_any_element()
    }

    fn mode_button(
        &self,
        id: &'static str,
        label: &'static str,
        mode: TasksMode,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .label(label)
            .selected(self.mode == mode)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.mode = mode;
                cx.notify();
            }))
    }

    /// Title stays on one line so the view buttons beside it are not pushed off.
    /// 前面加一根 3px 强调色竖条，作为 Hadron 风格的页面标识。
    fn header_title(&self, title: String, accent: Hsla) -> impl IntoElement {
        h_flex()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(div().w(px(3.)).h(px(18.)).rounded_full().bg(accent))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_xl()
                    .font_bold()
                    .child(title),
            )
    }

    /// Title, count, and view switcher that used to sit under the page bar.
    /// The shell draws this in the top bar so the name is not shown twice.
    pub fn chrome_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.state.with(|s| s.nav) == AppNav::Tags {
            let count = self.state.with(|s| s.repo.tag_count());
            return h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(div().text_xl().font_bold().child("标签"))
                .child(Tag::secondary().small().child(format!("{count} 项")))
                .into_any_element();
        }
        let (title, tasks, _) = self.filtered_tasks();
        let show_archive = self.state.with(|s| {
            s.nav == AppNav::Projects
                && s.active_project_id
                    .as_deref()
                    .is_some_and(|id| id != INBOX_PROJECT_ID)
        });
        if show_archive {
            return h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(self.header_title(title, cx.theme().primary))
                .child(div().flex_1())
                .child(
                    Button::new("project-new-task")
                        .small()
                        .icon(IconName::Plus)
                        .tooltip("新建任务")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_task_dialog(None, window, cx);
                        })),
                )
                .child(self.mode_button("mode-list", "列表", TasksMode::List, cx))
                .child(self.mode_button("mode-board", "看板", TasksMode::Board, cx))
                .child(self.mode_button("mode-calendar", "日历", TasksMode::Calendar, cx))
                .child(self.mode_button("mode-schedule", "时间表", TasksMode::Schedule, cx))
                .child(self.mode_button("mode-stats", "统计", TasksMode::Stats, cx))
                .child(
                    Button::new("rename-project")
                        .small()
                        .label("重命名")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_rename_dialog(window, cx);
                        })),
                )
                .child(
                    Button::new("delete-project")
                        .small()
                        .danger()
                        .label("删除")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_delete_project(window, cx);
                        })),
                )
                .child(
                    Button::new("archive-project")
                        .small()
                        .label("归档")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.archive_active_project(cx);
                        })),
                )
                .into_any_element();
        }

        let visible_count = tasks.iter().filter(|(_, depth)| *depth == 0).count();
        self.ensure_task_cache();
        let overdue = self.task_stats.overdue;
        h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(self.header_title(title, cx.theme().primary))
            .child(
                Tag::secondary()
                    .small()
                    .child(format!("{visible_count} 项")),
            )
            .when(overdue > 0, |row| {
                row.child(Tag::danger().small().child(format!("逾期 {overdue}")))
            })
            .child(div().flex_1())
            .child(self.mode_button("mode-list", "列表", TasksMode::List, cx))
            .child(self.mode_button("mode-board", "看板", TasksMode::Board, cx))
            .child(self.mode_button("mode-calendar", "日历", TasksMode::Calendar, cx))
            .child(self.mode_button("mode-schedule", "时间表", TasksMode::Schedule, cx))
            .child(self.mode_button("mode-stats", "统计", TasksMode::Stats, cx))
            .into_any_element()
    }

    fn toggle_skip_weekends(&mut self, cx: &mut Context<Self>) {
        self.state.with_mut(|s| {
            s.prefs.planner_skip_weekends = !s.prefs.planner_skip_weekends;
        });
        self.state.persist_prefs();
        cx.notify();
    }

    fn render_calendar_chip(
        task: Task,
        entity: WeakEntity<Self>,
        radius: Pixels,
        muted: Hsla,
        accent: Hsla,
        border: Hsla,
        selected: bool,
    ) -> impl IntoElement {
        let id = task.id.clone();
        let title = task.title.clone();
        let time_label = task
            .due_with_time
            .map(|ms| {
                let (h, m) = wb_domain::local_hour_minute(ms);
                format!("{h:02}:{m:02}")
            })
            .unwrap_or_default();
        v_flex()
            .id(SharedString::from(format!("cal-chip-{id}")))
            .w_full()
            .gap_0p5()
            .p_1p5()
            .rounded(radius)
            .border_1()
            .border_color(if selected { accent } else { border })
            .when(selected, |el| el.bg(accent.opacity(0.55)))
            .hover(move |s| s.bg(accent.opacity(0.4)))
            .cursor_pointer()
            .on_click({
                let entity = entity.clone();
                let id = id.clone();
                move |_, window, app| {
                    app.stop_propagation();
                    if let Some(e) = entity.upgrade() {
                        e.update(app, |this, cx| this.select_task(&id, window, cx));
                    }
                }
            })
            .child(div().text_xs().font_bold().child(title))
            .when(!time_label.is_empty(), |col| {
                col.child(div().text_xs().text_color(muted).child(time_label))
            })
    }
}

impl Render for TasksPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (_, task_rows, list_rows) = self.filtered_tasks();
        let entity = cx.weak_entity();
        let today = self.state.today();
        let stats = self.task_stats.clone();
        let radius = style::card_radius(cx);
        let border = style::hairline(cx);
        let muted = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let (focus_mode, proactive, nav) = self.state.with(|s| {
            (
                s.prefs.general.interface_mode == "focus",
                s.prefs.general.proactive_suggestions && s.prefs.general.interface_mode != "focus",
                s.nav,
            )
        });
        let suggestions: Vec<Task> = if proactive && nav == AppNav::Today {
            // 已展示的 id 先入集合：旧写法对每个候选都把整页行扫一遍。
            let shown_ids: std::collections::HashSet<&str> = task_rows
                .iter()
                .map(|(shown, _)| shown.id.as_str())
                .collect();
            self.task_cache
                .iter()
                .filter(|t| {
                    t.parent_id.is_none()
                        && !t.is_done
                        && t.due_day.is_none()
                        && t.due_with_time.is_none()
                        && !shown_ids.contains(t.id.as_str())
                })
                .take(5)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let selected_id = self.state.with(|s| s.selected_task_id.clone());
        let active_timer_id = self
            .state
            .with(|s| s.active_timer.as_ref().map(|(id, _)| id.clone()));

        let show_archive = self.state.with(|s| {
            s.nav == AppNav::Projects
                && s.active_project_id
                    .as_deref()
                    .is_some_and(|id| id != INBOX_PROJECT_ID)
        });
        if show_archive {
            self.sync_project_title(window, cx);
        }
        let tasks_view_owned;
        let tasks: &[(Task, usize)] = if show_archive {
            let query = self.task_query.read(cx).value().to_string();
            if query.trim().is_empty() {
                task_rows.as_slice()
            } else {
                tasks_view_owned = filter_task_rows(task_rows.as_slice(), &query);
                &tasks_view_owned
            }
        } else {
            task_rows.as_slice()
        };
        if show_archive && self.mode == TasksMode::Schedule {
            self.mode = TasksMode::List;
        }

        let body = if nav == AppNav::Tags {
            self.render_tag_list(radius, muted, border, accent, cx)
        } else {
            // 整页共用的子任务进度：与任务缓存一起按 revision 算好，每帧只借用。
            let child_counts = self.child_counts.clone();
            // 每行的标签也一次算完：以前每行都要单独锁一次 AppState 再扫标签表。
            let tag_index = self.tags_by_task.clone();
            match self.mode {
                TasksMode::List => {
                    let is_planner = self.state.with(|s| s.nav == AppNav::Planner);
                    if tasks.is_empty() {
                        let (title, desc) = if is_planner {
                            (
                                "计划是空的",
                                "用底部快速捕获写「今天 写报告」或「明天 10:00 开会」。",
                            )
                        } else if self.state.with(|s| s.prefs.general.show_empty_hints) {
                            (
                                "暂无任务",
                                "在底部输入一句话即可捕获，例如「明天 写周报 #工作 提前10分钟」。",
                            )
                        } else {
                            ("暂无任务", "当前列表是空的。")
                        };
                        Empty::new()
                            .header(
                                EmptyHeader::new()
                                    .title(EmptyTitle::new().child(title))
                                    .description(EmptyDescription::new().child(desc)),
                            )
                            .into_any_element()
                    } else {
                        // 虚拟列表：只构造视口内的行。之前这里把整页任务逐行拼成元素，
                        // 「已完成」页几千行时，任何一次 notify 都要重建整棵树。
                        self.sync_list_len(list_rows.len());
                        // 选中项可能来自命令面板 / 通知：换了一个选中就滚到它。
                        // 目标行可能还没测量过，第二帧按真实行高再对一次。
                        if let Some(sel) = selected_id.as_deref()
                            && self.revealed_selection.as_deref() != Some(sel)
                        {
                            if let Some(ix) = list_rows.iter().position(|row| {
                                matches!(row, TaskListRow::Task { task, .. } if task.id == sel)
                            }) {
                                self.list_state.scroll_to_reveal_item(ix);
                                cx.defer_in(window, move |this, _, _| {
                                    this.list_state.scroll_to_reveal_item(ix);
                                });
                            }
                            self.revealed_selection = Some(sel.to_string());
                        }
                        let ctx = TaskListCtx {
                            child_counts,
                            tag_index,
                            selected: selected_id,
                            timer: active_timer_id,
                            pending_delete: self.pending_delete_id.clone(),
                            today: today.clone(),
                            focus_mode,
                            // 只有「今日」有手动顺序：根任务可以拖动排序，子任务跟着父任务走。
                            drag_active: cx.has_active_drag() && nav == AppNav::Today,
                            drag_hover: self.drag_hover.clone(),
                            radius,
                            muted,
                            accent,
                        };
                        let ctx = Rc::new(ctx);
                        let rows = list_rows.clone();
                        let row_entity = entity.clone();
                        v_flex()
                            .gap_1()
                            .flex_1()
                            .min_h_0()
                            .child(gpui_kit::list(
                                self.list_state.clone(),
                                move |ix, _window, _cx| {
                                    let Some(row) = rows.get(ix) else {
                                        return div().into_any_element();
                                    };
                                    match row {
                                        TaskListRow::Header { day, count } => {
                                            let label = if *day == ctx.today {
                                                format!("今天 · {day}")
                                            } else if day.as_str() < ctx.today.as_str() {
                                                format!("逾期 · {day}")
                                            } else {
                                                day.clone()
                                            };
                                            v_flex()
                                                .pt_2()
                                                .pb_1()
                                                .child(
                                                    div()
                                                        .font_bold()
                                                        .text_sm()
                                                        .text_color(ctx.muted)
                                                        .child(format!("{label} · {count}")),
                                                )
                                                .into_any_element()
                                        }
                                        TaskListRow::Task { task, indent } => {
                                            let selected =
                                                ctx.selected.as_deref() == Some(task.id.as_str());
                                            let timing =
                                                ctx.timer.as_deref() == Some(task.id.as_str());
                                            let tag_label = ctx
                                                .tag_index
                                                .get(&task.id)
                                                .cloned()
                                                .unwrap_or_default();
                                            let pending_delete = ctx.pending_delete.as_deref()
                                                == Some(task.id.as_str());
                                            let drag = if ctx.drag_active && *indent == 0 {
                                                let hover = ctx
                                                    .drag_hover
                                                    .as_ref()
                                                    .filter(|(id, _)| id == &task.id)
                                                    .map(|(_, after)| *after);
                                                Some(TaskDragRow { lane: None, hover })
                                            } else {
                                                None
                                            };
                                            Self::render_task_row(
                                                task,
                                                &ctx.child_counts,
                                                row_entity.clone(),
                                                ctx.radius,
                                                ctx.muted,
                                                ctx.accent,
                                                &ctx.today,
                                                selected,
                                                *indent,
                                                timing,
                                                tag_label,
                                                pending_delete,
                                                ctx.focus_mode,
                                                drag,
                                            )
                                            .into_any_element()
                                        }
                                    }
                                },
                            ))
                            .into_any_element()
                    }
                }
                TasksMode::Board => {
                    // 列内顺序走 `board_order`：拖过的列按手动顺序，没拖过按原顺序。
                    let lanes: [(&'static str, &str, &str, u8); 3] = [
                        ("active", "进行中", "已有计划日或时刻", 0),
                        ("backlog", "待排期", "还没有安排到某一天", 1),
                        ("done", "已完成", "重复任务会推进到下一次", 2),
                    ];
                    let drag_active = cx.has_active_drag();
                    let drag_hover = self.drag_hover.clone();
                    let columns: Vec<_> = lanes
                        .into_iter()
                        .map(|(lane_key, label, hint, lane)| {
                            let move_id = selected_id.clone();
                            let move_entity = entity.clone();
                            let col: Vec<&Task> = self.lane_roots(lane_key, tasks);
                            let rows: Vec<_> = col
                                .into_iter()
                                .map(|task| {
                                    let selected = selected_id.as_deref() == Some(task.id.as_str());
                                    let timing =
                                        active_timer_id.as_deref() == Some(task.id.as_str());
                                    let tag_label =
                                        tag_index.get(&task.id).cloned().unwrap_or_default();
                                    let pending_delete =
                                        self.pending_delete_id.as_deref() == Some(task.id.as_str());
                                    let hover = if drag_active {
                                        drag_hover
                                            .as_ref()
                                            .filter(|(id, _)| id == &task.id)
                                            .map(|(_, after)| *after)
                                    } else {
                                        None
                                    };
                                    Self::render_task_row(
                                        task,
                                        &child_counts,
                                        entity.clone(),
                                        radius,
                                        muted,
                                        accent,
                                        &today,
                                        selected,
                                        0,
                                        timing,
                                        tag_label,
                                        pending_delete,
                                        focus_mode,
                                        Some(TaskDragRow {
                                            lane: Some(lane_key),
                                            hover,
                                        }),
                                    )
                                    .into_any_element()
                                })
                                .collect();
                            v_flex()
                                .flex_1()
                                .gap_2()
                                .p_3()
                                .rounded(radius)
                                .border_1()
                                .border_color(border)
                                .bg(style::card(cx).opacity(0.55))
                                .overflow_y_scrollbar()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .font_bold()
                                                        .child(format!("{label} · {}", rows.len())),
                                                )
                                                .child(
                                                    div().text_xs().text_color(muted).child(hint),
                                                ),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!("lane-{lane}")))
                                                .xsmall()
                                                .label("移入")
                                                .disabled(move_id.is_none())
                                                .on_click(move |_, _, app| {
                                                    let Some(id) = move_id.clone() else {
                                                        return;
                                                    };
                                                    if let Some(e) = move_entity.upgrade() {
                                                        e.update(app, |this, cx| {
                                                            this.place_in_lane(&id, lane, cx);
                                                        });
                                                    }
                                                }),
                                        ),
                                )
                                .children(rows)
                                .into_any_element()
                        })
                        .collect();
                    h_flex()
                        .gap_3()
                        .flex_1()
                        .children(columns)
                        .into_any_element()
                }
                TasksMode::Calendar => {
                    let (skip, monday) = self.state.with(|s| {
                        (
                            s.prefs.planner_skip_weekends,
                            s.prefs.general.week_starts_on != "sunday",
                        )
                    });
                    let week_start = start_of_week(&today, monday);
                    let day_cols = planner_day_columns(&week_start, PLANNER_CALENDAR_COLUMNS, skip);
                    let roots: Vec<Task> = tasks
                        .iter()
                        .filter(|(_, d)| *d == 0)
                        .map(|(t, _)| t.clone())
                        .collect();
                    let (overdue, buckets) = bucket_tasks_for_calendar(&roots, &day_cols);
                    let mut col_els: Vec<AnyElement> = Vec::new();
                    if !overdue.is_empty() {
                        let chips: Vec<_> = overdue
                            .into_iter()
                            .map(|task| {
                                let selected = selected_id.as_deref() == Some(task.id.as_str());
                                Self::render_calendar_chip(
                                    task,
                                    entity.clone(),
                                    radius,
                                    muted,
                                    accent,
                                    border,
                                    selected,
                                )
                                .into_any_element()
                            })
                            .collect();
                        col_els.push(
                            v_flex()
                                .w(px(132.))
                                .gap_1()
                                .p_2()
                                .rounded(radius)
                                .border_1()
                                .border_color(border)
                                .overflow_y_scrollbar()
                                .child(
                                    div()
                                        .font_bold()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(format!("逾期 · {}", chips.len())),
                                )
                                .children(chips)
                                .into_any_element(),
                        );
                    }
                    for (day, day_tasks) in day_cols.iter().zip(buckets) {
                        let is_today = day == &today;
                        let weekday = weekday_cn_short(day);
                        let md = day.get(5..).unwrap_or(day.as_str()).to_string();
                        let header = if is_today {
                            format!("今天 · 周{weekday} · {md}")
                        } else {
                            format!("周{weekday} · {md}")
                        };
                        let chips: Vec<_> = day_tasks
                            .into_iter()
                            .map(|task| {
                                let selected = selected_id.as_deref() == Some(task.id.as_str());
                                Self::render_calendar_chip(
                                    task,
                                    entity.clone(),
                                    radius,
                                    muted,
                                    accent,
                                    border,
                                    selected,
                                )
                                .into_any_element()
                            })
                            .collect();
                        let count = chips.len();
                        let day_for_click = day.clone();
                        let day_entity = entity.clone();
                        col_els.push(
                            v_flex()
                                .w(px(148.))
                                .gap_1()
                                .p_2()
                                .rounded(radius)
                                .border_1()
                                .border_color(if is_today { accent } else { border })
                                .when(is_today, |col| col.bg(accent.opacity(0.12)))
                                .overflow_y_scrollbar()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("cal-day-{day}")))
                                        .cursor_pointer()
                                        .font_bold()
                                        .text_xs()
                                        .text_color(if is_today { accent } else { muted })
                                        .child(format!("{header} · {count}"))
                                        .hover(|style| style.text_color(accent))
                                        .on_click(move |_, _, app| {
                                            if let Some(pane) = day_entity.upgrade() {
                                                pane.update(app, |this, cx| {
                                                    let Some(id) = this
                                                        .state
                                                        .with(|s| s.selected_task_id.clone())
                                                    else {
                                                        return;
                                                    };
                                                    this.schedule_day(
                                                        &id,
                                                        Some(day_for_click.clone()),
                                                        cx,
                                                    );
                                                });
                                            }
                                        }),
                                )
                                .when(count == 0, |col| {
                                    col.child(div().text_xs().text_color(muted).child("点标题放入"))
                                })
                                .children(chips)
                                .into_any_element(),
                        );
                    }
                    v_flex()
                        .gap_2()
                        .flex_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().text_xs().text_color(muted).child(format!(
                                    "{} 列 · 自 {today}{} · 先选任务，再点日期标题",
                                    PLANNER_CALENDAR_COLUMNS,
                                    if skip { " · 已跳过周末" } else { "" }
                                )))
                                .child(div().flex_1())
                                .child(
                                    Button::new("cal-skip-weekends")
                                        .xsmall()
                                        .label(if skip { "显示周末" } else { "跳过周末" })
                                        .selected(skip)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_skip_weekends(cx);
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .flex_1()
                                .overflow_x_scrollbar()
                                .children(col_els),
                        )
                        .into_any_element()
                }
                TasksMode::Schedule => self.render_schedule_body(
                    tasks,
                    &today,
                    &selected_id,
                    entity.clone(),
                    radius,
                    muted,
                    accent,
                    border,
                    cx,
                ),
                TasksMode::Stats => {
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
                        .into_iter()
                        .map(|(pid, n)| {
                            let title = projects
                                .iter()
                                .find(|p| p.id == pid)
                                .map(|p| p.title.clone())
                                .unwrap_or_else(|| pid.clone());
                            let width = if max_project == 0 {
                                0.0
                            } else {
                                n as f32 / max_project as f32 * 100.0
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
                                .child(
                                    Progress::new(SharedString::from(format!("proj-{pid}")))
                                        .value(width),
                                )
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
        };

        v_flex()
            .size_full()
            .min_h_0()
            .gap_3()
            .p_4()
            .when(show_archive, |col| {
                col.child(Input::new(&self.task_query).cleanable(true))
            })
            .when(nav != AppNav::Tags && !suggestions.is_empty(), |col| {
                let entity = entity.clone();
                col.child(
                    v_flex()
                        .gap_2()
                        .p_3()
                        .rounded(radius)
                        .border_1()
                        .border_color(border)
                        .bg(accent.opacity(0.12))
                        .child(div().text_sm().font_bold().child("主动任务推荐"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child("未排期任务，可加入今日"),
                        )
                        .children(suggestions.into_iter().map(|task| {
                            let id = task.id.clone();
                            let title = task.title.clone();
                            let entity = entity.clone();
                            let day = today.clone();
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().text_sm().child(title))
                                .child(
                                    Button::new(SharedString::from(format!("suggest-{id}")))
                                        .xsmall()
                                        .primary()
                                        .label("加入今日")
                                        .on_click(move |_, _, app| {
                                            if let Some(e) = entity.upgrade() {
                                                e.update(app, |this, cx| {
                                                    this.schedule_day(&id, Some(day.clone()), cx);
                                                });
                                            }
                                        }),
                                )
                        })),
                )
            })
            .child(v_flex().flex_1().min_h_0().overflow_hidden().child(body))
            .when(nav != AppNav::Tags, |col| {
                col.child(Input::new(&self.capture).cleanable(true))
            })
    }
}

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
