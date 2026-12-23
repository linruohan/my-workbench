use crate::state::AppState;
use crate::style;
use crate::timed_deliver::{fire_timed_task, skip_timed_task};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Selectable as _, *};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use wb_domain::{
    EndMode, TIMED_TASK_MISS_GRACE_MS, TimedIntervalUnit, TimedRunOutcome, TimedRunRecord,
    TimedRunState, TimedSchedule, TimedSchedulePreset, TimedTask, create_timed_task_draft,
    format_local_day, format_timed_instant, is_timed_task_auto_due, is_timed_task_missed,
    local_hour_minute, make_custom_schedule_ending, make_once_on_day, make_preset_schedule,
    patch_timed_task, set_timed_task_enabled, timed_order_indices, timed_preset_label,
    timed_run_outcome_label, timed_run_state, timed_run_state_label, timed_schedule_label,
};
use wb_store::now_ms;

mod chrome;
mod composer;
mod detail;
mod list;
mod render;

pub(in crate::views::timed) use chrome::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SchedulePick {
    Preset(TimedSchedulePreset),
    Once,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimedDetailTab {
    Detail,
    History,
}

impl TimedDetailTab {
    fn index(self) -> usize {
        match self {
            Self::Detail => 0,
            Self::History => 1,
        }
    }

    fn from_index(index: usize) -> Self {
        if index == 1 {
            Self::History
        } else {
            Self::Detail
        }
    }
}

pub struct TimedPane {
    state: AppState,
    title: Entity<InputState>,
    command: Entity<InputState>,
    custom_every: Entity<InputState>,
    custom_at: Entity<InputState>,
    custom_end: Entity<InputState>,
    custom_end_at: Entity<InputState>,
    once_day: Entity<InputState>,
    custom_unit: TimedIntervalUnit,
    end_limited: bool,
    pick: SchedulePick,
    pending_delete_id: Option<String>,
    editing_id: Option<String>,
    composer_open: bool,
    open_id: Option<String>,
    detail_tab: TimedDetailTab,
    /// 定时任务列表（按 `data_revision` 失效）：详情面板和列表每帧都要它，
    /// 之前是每帧从仓库整份克隆一遍。
    tasks_rev: u64,
    tasks_cache: Vec<TimedTask>,
    /// 详情页的历史记录，键为（数据代次, 任务 id）。
    runs_cache: Option<(u64, String, Vec<TimedRunRecord>)>,
}

impl TimedPane {
    pub fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            state,
            title: cx.new(|cx| InputState::new(window, cx).placeholder("标题，例如：晨间简报")),
            command: cx.new(|cx| {
                InputState::new(window, cx).placeholder("写进当前工作区会话的指令；留空则只发通知")
            }),
            custom_every: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("间隔")
                    .default_value("2")
            }),
            custom_at: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("时刻 HH:MM")
                    .default_value("09:00")
            }),
            custom_end: cx.new(|cx| InputState::new(window, cx).placeholder("终止日期 YYYY-MM-DD")),
            custom_end_at: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("终止时间 HH:MM")
                    .default_value("18:00")
            }),
            once_day: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("日期 YYYY-MM-DD")
                    .default_value(format_local_day(now_ms()))
            }),
            custom_unit: TimedIntervalUnit::Day,
            end_limited: false,
            pick: SchedulePick::Preset(TimedSchedulePreset::Daily),
            pending_delete_id: None,
            editing_id: None,
            composer_open: false,
            open_id: None,
            detail_tab: TimedDetailTab::Detail,
            tasks_rev: u64::MAX,
            tasks_cache: Vec::new(),
            runs_cache: None,
        }
    }

    /// 借用仓库里的定时任务；仓库没变就继续用上一份，不再每帧克隆。
    fn ensure_tasks(&mut self) -> &[TimedTask] {
        let rev = self.state.with(|s| s.repo.data_revision());
        if self.tasks_rev != rev {
            self.tasks_cache = self.state.with(|s| s.repo.list_timed_tasks());
            self.tasks_rev = rev;
        }
        &self.tasks_cache
    }

    /// 详情页历史：同一任务、同一数据代次只克隆一次。
    fn ensure_runs(&mut self, id: &str) -> &[TimedRunRecord] {
        let rev = self.state.with(|s| s.repo.data_revision());
        if let Some((cached_rev, cached_id, _)) = &self.runs_cache
            && *cached_rev == rev
            && cached_id == id
        {
            return match &self.runs_cache {
                Some((_, _, runs)) => runs.as_slice(),
                None => &[],
            };
        }
        let runs = self.state.with(|s| s.repo.list_timed_runs(id));
        self.runs_cache = Some((rev, id.to_string(), runs));
        match &self.runs_cache {
            Some((_, _, runs)) => runs.as_slice(),
            None => &[],
        }
    }

    fn form_title_command(&self, cx: &Context<Self>) -> (String, String) {
        let title = self.title.read(cx).value().to_string();
        let command = self.command.read(cx).value().to_string();
        let title = if title.trim().is_empty() {
            "未命名定时任务".to_string()
        } else {
            title.trim().to_string()
        };
        (title, command)
    }

    fn set_input(input: &Entity<InputState>, value: String, window: &mut Window, cx: &mut App) {
        input.update(cx, |input, cx| input.set_value(value, window, cx));
    }

    fn reset_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_id = None;
        self.pick = SchedulePick::Preset(TimedSchedulePreset::Daily);
        self.custom_unit = TimedIntervalUnit::Day;
        self.end_limited = false;
        Self::set_input(&self.title, String::new(), window, cx);
        Self::set_input(&self.command, String::new(), window, cx);
        Self::set_input(&self.custom_every, "2".into(), window, cx);
        Self::set_input(&self.custom_at, "09:00".into(), window, cx);
        Self::set_input(&self.custom_end, String::new(), window, cx);
        Self::set_input(&self.custom_end_at, "18:00".into(), window, cx);
        Self::set_input(&self.once_day, format_local_day(now_ms()), window, cx);
    }

    fn clock_value(&self, cx: &Context<Self>) -> String {
        let at = self.custom_at.read(cx).value().to_string();
        if at.trim().is_empty() {
            "09:00".to_string()
        } else {
            at.trim().to_string()
        }
    }

    fn current_schedule(&self, cx: &Context<Self>) -> TimedSchedule {
        let at = self.clock_value(cx);
        match self.pick {
            SchedulePick::Preset(TimedSchedulePreset::Hourly) => {
                make_preset_schedule(TimedSchedulePreset::Hourly, "00:00")
            }
            SchedulePick::Preset(preset) => make_preset_schedule(preset, &at),
            SchedulePick::Once => {
                let day = self.once_day.read(cx).value().to_string();
                make_once_on_day(day.trim(), &at, now_ms())
            }
            SchedulePick::Custom => {
                let every = self
                    .custom_every
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<i64>()
                    .unwrap_or(1)
                    .max(1);
                let (end_day, end_clock) = if self.end_limited {
                    let day = self.custom_end.read(cx).value().to_string();
                    let clock = self.custom_end_at.read(cx).value().to_string();
                    (
                        (!day.trim().is_empty()).then(|| day.trim().to_string()),
                        (!clock.trim().is_empty()).then(|| clock.trim().to_string()),
                    )
                } else {
                    (None, None)
                };
                make_custom_schedule_ending(
                    every,
                    self.custom_unit,
                    &at,
                    end_day.as_deref(),
                    end_clock.as_deref(),
                )
            }
        }
    }

    fn commit_schedule(&mut self, schedule: TimedSchedule, cx: &mut Context<Self>) {
        let (title, command) = self.form_title_command(cx);
        if let Some(id) = self.editing_id.clone() {
            let now = now_ms();
            let updated = self.state.with(|s| {
                s.repo.get_timed_task(&id).cloned().map(|task| {
                    patch_timed_task(
                        &task,
                        Some(&title),
                        Some(&command),
                        Some(Some(schedule.clone())),
                        None,
                        None,
                        now,
                    )
                })
            });
            if let Some(task) = updated {
                self.state.with_mut(|s| s.repo.upsert_timed_task(task));
            } else {
                self.insert_new(&title, &command, schedule);
            }
        } else {
            self.insert_new(&title, &command, schedule);
        }
        self.editing_id = None;
        self.composer_open = false;
        crate::state::persist_in_background(self.state.clone(), cx);
        cx.notify();
    }

    fn commit_composer(&mut self, cx: &mut Context<Self>) -> bool {
        let schedule = self.current_schedule(cx);
        self.commit_schedule(schedule, cx);
        true
    }

    fn insert_new(&self, title: &str, command: &str, schedule: TimedSchedule) {
        let task = create_timed_task_draft(Some(title), Some(command), Some(schedule), now_ms());
        self.state.with_mut(|s| s.repo.upsert_timed_task(task));
    }

    fn dismiss_composer(&mut self, cx: &mut Context<Self>) {
        self.composer_open = false;
        self.editing_id = None;
        cx.notify();
    }
}

mod actions;
