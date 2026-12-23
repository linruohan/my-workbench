//! 任务新建 / 查看 / 编辑共用的弹窗表单。

use crate::state::AppState;
use crate::style;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::calendar::Date;
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState, DateTime};
use gpui_kit::component::dialog::Confirm;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::time_field::TimePrecision;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wb_domain::{
    INBOX_PROJECT_ID, ReminderOptionId, SchedulePatch, Task, TimedSchedulePreset,
    apply_schedule_patch, at_local_time, create_task_draft, milliseconds_diff_to_remind_option,
    remind_option_label, set_task_repeat_preset, shift_remind_at, task_repeat_preset,
};
use wb_store::now_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskStatus {
    Todo,
    Doing,
    Done,
}

impl TaskStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Todo => "待办",
            Self::Doing => "进行中",
            Self::Done => "已完成",
        }
    }

    fn from_task(task: &Task) -> Self {
        if task.is_done {
            Self::Done
        } else if task.due_day.is_some() || task.due_with_time.is_some() {
            Self::Doing
        } else {
            Self::Todo
        }
    }
}

pub struct TaskForm {
    state: AppState,
    task_id: Option<String>,
    project_id: String,
    status: TaskStatus,
    repeat: Option<TimedSchedulePreset>,
    repeat_open: bool,
    tag_ids: Vec<String>,
    pending_subtasks: Vec<String>,
    title: Entity<InputState>,
    notes: Entity<InputState>,
    subtask: Entity<InputState>,
    tag_input: Entity<InputState>,
    start: Entity<DatePickerState>,
    deadline: Entity<DatePickerState>,
    plan_remind: ReminderOptionId,
    deadline_remind: ReminderOptionId,
    _subs: Vec<Subscription>,
}

impl TaskForm {
    pub fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("任务标题"));
        let notes = cx.new(|cx| InputState::new(window, cx).placeholder("补充说明、清单或上下文"));
        let subtask = cx.new(|cx| InputState::new(window, cx).placeholder("添加子任务，回车确认"));
        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("新标签，回车添加"));
        let start = cx.new(|cx| {
            DatePickerState::new(window, cx)
                .time_precision(TimePrecision::Minute)
                .date_format("%Y年%m月%d日 %H:%M")
        });
        let deadline = cx.new(|cx| {
            DatePickerState::new(window, cx)
                .time_precision(TimePrecision::Minute)
                .date_format("%Y年%m月%d日 %H:%M")
        });
        let mut this = Self {
            state,
            task_id: None,
            project_id: INBOX_PROJECT_ID.to_string(),
            status: TaskStatus::Todo,
            repeat: None,
            repeat_open: false,
            tag_ids: Vec::new(),
            pending_subtasks: Vec::new(),
            title: title.clone(),
            notes: notes.clone(),
            subtask: subtask.clone(),
            tag_input: tag_input.clone(),
            start: start.clone(),
            deadline,
            plan_remind: ReminderOptionId::None,
            deadline_remind: ReminderOptionId::None,
            _subs: Vec::new(),
        };
        this._subs.push(
            cx.subscribe_in(&subtask, window, |this, input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    // 单行输入会把 Enter 继续交给对话框的确认动作，窗口会因此关掉。
                    cx.stop_propagation();
                    let text = input.read(cx).value().to_string();
                    if !text.trim().is_empty() {
                        this.add_subtask(text.trim(), cx);
                        input.update(cx, |input, cx| input.set_value("", window, cx));
                    }
                }
            }),
        );
        this._subs.push(
            cx.subscribe_in(&tag_input, window, |this, input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    if !text.trim().is_empty() {
                        this.add_tag(text.trim(), cx);
                        input.update(cx, |input, cx| input.set_value("", window, cx));
                    }
                }
            }),
        );
        this._subs
            .push(cx.subscribe_in(&start, window, |this, _, event, _, cx| {
                let DatePickerEvent::Change(value) = event;
                if this.status == TaskStatus::Done {
                    return;
                }
                let next = if value.start().is_some() {
                    TaskStatus::Doing
                } else {
                    TaskStatus::Todo
                };
                if this.status != next {
                    this.status = next;
                    cx.notify();
                }
            }));
        this
    }

    pub fn is_editing(&self) -> bool {
        self.task_id.is_some()
    }

    pub fn focus_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.title.update(cx, |input, cx| input.focus(window, cx));
    }

    pub fn subtitle(&self, cx: &App) -> String {
        let created = self.task_id.as_ref().and_then(|id| {
            self.state
                .with(|s| s.repo.get_task(id).map(|task| task.created_at))
        });
        let deadline = picker_ms(&self.deadline, cx);
        match (created, deadline) {
            (Some(created), Some(deadline)) => {
                format!("{} · 截止 {}", format_cn(created), format_cn(deadline))
            }
            (Some(created), None) => format_cn(created),
            (None, Some(deadline)) => format!("截止 {}", format_cn(deadline)),
            (None, None) => "填写标题后保存".into(),
        }
    }
}

impl TaskForm {
    pub(in crate::views::task_form) fn subtask_rows(&self) -> Vec<String> {
        let mut rows = self.pending_subtasks.clone();
        if let Some(id) = &self.task_id {
            let mut saved = self.state.with(|s| {
                s.repo
                    .list_tasks()
                    .into_iter()
                    .filter(|task| task.parent_id.as_deref() == Some(id.as_str()))
                    .map(|task| task.title)
                    .collect::<Vec<_>>()
            });
            rows.append(&mut saved);
        }
        rows
    }
}

mod actions;
mod load;
mod render;
mod tags;
mod widgets;

pub(in crate::views::task_form) use widgets::*;
