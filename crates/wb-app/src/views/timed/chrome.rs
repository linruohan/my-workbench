//! 定时任务页的预览、状态与计划选项。

use super::*;

pub(in crate::views::timed) fn command_preview(command: &str) -> String {
    let flat = command.trim().replace('\n', " ");
    if flat.is_empty() {
        return "未填写指令，到期只发通知".into();
    }
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() > 96 {
        format!("{}…", chars.into_iter().take(96).collect::<String>())
    } else {
        flat
    }
}

pub(in crate::views::timed) fn format_run_time(ms: i64) -> String {
    let day = format_local_day(ms);
    let (hour, minute) = local_hour_minute(ms);
    format!("{day} {hour:02}:{minute:02}")
}

pub(in crate::views::timed) fn status_tag(state: TimedRunState) -> Tag {
    let label = timed_run_state_label(state);
    match state {
        TimedRunState::Missed | TimedRunState::Due => Tag::danger().xsmall().child(label),
        TimedRunState::Soon => Tag::warning().xsmall().child(label),
        TimedRunState::Scheduled => Tag::success().xsmall().child(label),
        TimedRunState::Disabled => Tag::secondary().xsmall().child(label),
        TimedRunState::Unscheduled => Tag::secondary().xsmall().outline().child(label),
    }
}

pub(in crate::views::timed) fn outcome_tag(status: TimedRunOutcome) -> Tag {
    let label = timed_run_outcome_label(status);
    match status {
        TimedRunOutcome::Executed => Tag::success().xsmall().child(label),
        TimedRunOutcome::Skipped => Tag::secondary().xsmall().outline().child(label),
    }
}

pub(in crate::views::timed) fn paint_choice(button: Button, selected: bool) -> Button {
    if selected {
        button.primary().selected(true)
    } else {
        button.outline()
    }
}

pub(in crate::views::timed) fn paint_enabled(button: Button, enabled: bool) -> Button {
    if enabled {
        button
            .success()
            .selected(true)
            .label("启用")
            .tooltip("当前启用，点击停用")
    } else {
        button.outline().label("停用").tooltip("当前停用，点击启用")
    }
}

pub(in crate::views::timed) fn preset_choices(
    pick: SchedulePick,
    pane: WeakEntity<TimedPane>,
) -> Vec<Button> {
    [
        TimedSchedulePreset::Hourly,
        TimedSchedulePreset::Daily,
        TimedSchedulePreset::Weekdays,
        TimedSchedulePreset::Weekly,
        TimedSchedulePreset::Monthly,
    ]
    .into_iter()
    .map(|preset| {
        let selected = matches!(pick, SchedulePick::Preset(current) if current == preset);
        let label = timed_preset_label(preset);
        paint_choice(
            Button::new(SharedString::from(format!("pick-{label}")))
                .small()
                .label(label),
            selected,
        )
        .on_click({
            let pane = pane.clone();
            move |_, _, cx| {
                pane.update(cx, |this, cx| {
                    this.pick = SchedulePick::Preset(preset);
                    cx.notify();
                })
                .ok();
            }
        })
    })
    .collect()
}
