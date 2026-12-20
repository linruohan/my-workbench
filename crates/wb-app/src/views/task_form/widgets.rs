//! 任务表单的菜单、日期与标签控件。

use super::*;

pub(in crate::views::task_form) fn tag_chip(
    form: WeakEntity<TaskForm>,
    id: String,
    title: String,
    danger: Hsla,
) -> impl IntoElement {
    let tag_id = id.clone();
    Tag::secondary().xsmall().outline().child(
        h_flex()
            .items_center()
            .gap_1()
            .child(format!("#{title}"))
            .child(
                div()
                    .id(SharedString::from(format!("task-tag-x-{id}")))
                    .cursor_pointer()
                    .hover(move |style| style.text_color(danger))
                    .child(Icon::new(IconName::Close).xsmall())
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        form.update(cx, |form, cx| form.remove_tag(&tag_id, cx))
                            .ok();
                    }),
            ),
    )
}

pub(in crate::views::task_form) fn remind_option_of(
    due: Option<i64>,
    remind_at: Option<i64>,
) -> ReminderOptionId {
    match (due, remind_at) {
        (Some(due), Some(at)) => milliseconds_diff_to_remind_option(due.saturating_sub(at)),
        _ => ReminderOptionId::None,
    }
}

const REMIND_OPTIONS: [ReminderOptionId; 7] = [
    ReminderOptionId::None,
    ReminderOptionId::AtStart,
    ReminderOptionId::M5,
    ReminderOptionId::M10,
    ReminderOptionId::M15,
    ReminderOptionId::M30,
    ReminderOptionId::H1,
];

pub(in crate::views::task_form) fn remind_menu(
    form: WeakEntity<TaskForm>,
    id: &'static str,
    current: ReminderOptionId,
    plan: bool,
) -> impl IntoElement {
    Button::new(id)
        .small()
        .outline()
        .w_full()
        .dropdown_caret(true)
        .label(remind_option_label(current))
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            REMIND_OPTIONS.into_iter().fold(menu, |menu, option| {
                let form = form.clone();
                menu.item(
                    PopupMenuItem::new(remind_option_label(option))
                        .checked(option == current)
                        .on_click(move |_, _, cx| {
                            form.update(cx, |form, cx| {
                                if plan {
                                    form.set_plan_remind(option, cx);
                                } else {
                                    form.set_deadline_remind(option, cx);
                                }
                            })
                            .ok();
                        }),
                )
            })
        })
}

pub(in crate::views::task_form) fn field(
    label: &'static str,
    muted: Hsla,
    control: impl IntoElement,
) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(div().text_xs().text_color(muted).child(label))
        .child(control)
}

pub(in crate::views::task_form) fn project_menu(
    form: WeakEntity<TaskForm>,
    current: String,
    label: String,
) -> impl IntoElement {
    let menu_form = form.clone();
    Button::new("task-project")
        .small()
        .outline()
        .w_full()
        .dropdown_caret(true)
        .label(label)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, cx| {
            let Some(form) = menu_form.upgrade() else {
                return menu;
            };
            let projects = form.read(cx).state.with(|s| {
                s.repo
                    .list_projects()
                    .into_iter()
                    .filter(|project| !project.is_archived || project.id == INBOX_PROJECT_ID)
                    .map(|project| (project.id, project.title))
                    .collect::<Vec<_>>()
            });
            projects.into_iter().fold(menu, |menu, (id, title)| {
                let form = menu_form.clone();
                let picked = id.clone();
                menu.item(PopupMenuItem::new(title).checked(id == current).on_click(
                    move |_, _, cx| {
                        form.update(cx, |form, cx| form.set_project(picked.clone(), cx))
                            .ok();
                    },
                ))
            })
        })
}

pub(in crate::views::task_form) fn status_menu(
    form: WeakEntity<TaskForm>,
    current: TaskStatus,
    label: &'static str,
) -> impl IntoElement {
    Button::new("task-status")
        .small()
        .outline()
        .w_full()
        .dropdown_caret(true)
        .label(label)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            [TaskStatus::Todo, TaskStatus::Doing, TaskStatus::Done]
                .into_iter()
                .fold(menu, |menu, status| {
                    let form = form.clone();
                    menu.item(
                        PopupMenuItem::new(status.label())
                            .checked(status == current)
                            .on_click(move |_, window, cx| {
                                form.update(cx, |form, cx| form.set_status(status, window, cx))
                                    .ok();
                            }),
                    )
                })
        })
}

pub(in crate::views::task_form) fn tag_menu(
    form: WeakEntity<TaskForm>,
    selected: Vec<String>,
    label: String,
) -> impl IntoElement {
    let menu_form = form.clone();
    Button::new("task-tags")
        .small()
        .outline()
        .w_full()
        .dropdown_caret(true)
        .label(label)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, cx| {
            let Some(form) = menu_form.upgrade() else {
                return menu;
            };
            let tags = form.read(cx).state.with(|s| {
                s.repo
                    .list_tags()
                    .into_iter()
                    .map(|tag| (tag.id, tag.title))
                    .collect::<Vec<_>>()
            });
            if tags.is_empty() {
                return menu.item(PopupMenuItem::new("还没有标签").disabled(true));
            }
            tags.into_iter().fold(menu, |menu, (id, title)| {
                let form = menu_form.clone();
                let picked = id.clone();
                menu.item(
                    PopupMenuItem::new(format!("#{title}"))
                        .checked(selected.iter().any(|tag_id| tag_id == &id))
                        .on_click(move |_, _, cx| {
                            form.update(cx, |form, cx| form.toggle_tag(&picked, cx))
                                .ok();
                        }),
                )
            })
        })
}

pub(in crate::views::task_form) fn picker_ms(
    picker: &Entity<DatePickerState>,
    cx: &App,
) -> Option<i64> {
    match picker.read(cx).date_time() {
        DateTime::Single(Some(when)) => civil_to_ms(when),
        _ => None,
    }
}

pub(in crate::views::task_form) fn write_picker(
    picker: &Entity<DatePickerState>,
    ms: Option<i64>,
    window: &mut Window,
    cx: &mut Context<TaskForm>,
) {
    picker.update(cx, |state, cx| {
        if let Some(when) = ms.and_then(ms_to_civil) {
            state.set_date_time(when, window, cx);
        } else {
            state.set_date(Date::Single(None), window, cx);
        }
    });
}

pub(in crate::views::task_form) fn ms_to_civil(ms: i64) -> Option<jiff::civil::DateTime> {
    let zoned = jiff::Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(zoned.datetime())
}

pub(in crate::views::task_form) fn civil_to_ms(when: jiff::civil::DateTime) -> Option<i64> {
    when.to_zoned_datetime(jiff::tz::TimeZone::system())
        .ok()
        .map(|zoned| zoned.timestamp().as_millisecond())
}

pub(in crate::views::task_form) fn format_cn(ms: i64) -> String {
    use chrono::{Datelike as _, TimeZone as _, Timelike as _};
    let dt = chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(chrono::Local::now);
    format!(
        "{}月{}日 {:02}:{:02}",
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    )
}
