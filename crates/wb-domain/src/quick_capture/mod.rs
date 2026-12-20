use crate::date::{add_local_days, at_local_time, format_local_day};
use crate::reminder::{remind_option_to_milliseconds, shift_remind_at};
use crate::types::{INBOX_PROJECT_ID, ReminderOptionId};
use regex::Regex;

#[derive(Debug, Clone, PartialEq)]
pub struct QuickCaptureResult {
    pub title: String,
    pub project_title: Option<String>,
    pub project_id: Option<String>,
    pub due_day: Option<String>,
    pub due_with_time: Option<i64>,
    pub deadline_day: Option<String>,
    pub deadline_with_time: Option<i64>,
    pub deadline_remind_at: Option<i64>,
    pub remind_option: ReminderOptionId,
    pub remind_at: Option<i64>,
    pub summary: Vec<String>,
}

#[cfg(test)]
mod tests;
mod tokens;

use tokens::*;

pub fn parse_quick_capture(
    input: &str,
    now_ms: i64,
    _workday_start_hour: Option<u32>,
) -> QuickCaptureResult {
    let mut text = input.trim().to_string();
    let today = format_local_day(now_ms);
    let mut summary = Vec::new();

    let mut project_title = None;
    if let Some(caps) = PROJECT_RE.captures(&text) {
        project_title = Some(caps.get(1).unwrap().as_str().to_string());
        text = PROJECT_RE.replace(&text, " ").to_string();
        text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        summary.push(format!("项目 #{}", project_title.as_ref().unwrap()));
    }

    let mut deadline_day = None;
    let mut deadline_with_time = None;
    if let Some(idx) = text.find("截止") {
        let rest = text[idx + "截止".len()..].to_string();
        let rest_trim = rest.trim_start();
        let mut consumed_deadline = String::from("截止");
        if rest_trim.starts_with("今天") {
            deadline_day = Some(today.clone());
            consumed_deadline.push_str("今天");
        } else if rest_trim.starts_with("明天") {
            deadline_day = add_local_days(&today, 1);
            consumed_deadline.push_str("明天");
        } else if rest_trim.starts_with("周五") || rest_trim.starts_with("星期五") {
            let label = if rest_trim.starts_with("星期五") {
                "星期五"
            } else {
                "周五"
            };
            deadline_day = next_weekday(&today, 5);
            consumed_deadline.push_str(label);
        } else if let Some(caps) = Regex::new(r"^下周([日天一二三四五六])")
            .ok()
            .and_then(|re| re.captures(rest_trim))
        {
            let ch = caps.get(1).unwrap().as_str().chars().next().unwrap();
            if let Some(wd) = weekday_num(ch) {
                deadline_day = next_weekday(&today, wd).and_then(|d| add_local_days(&d, 7));
                consumed_deadline.push_str(caps.get(0).unwrap().as_str());
            }
        } else if let Some((day, c)) = parse_month_day_token(rest_trim, &today) {
            deadline_day = Some(day);
            consumed_deadline.push_str(&c);
        }
        if let Some(day) = deadline_day.clone() {
            text = text.replacen(&consumed_deadline, " ", 1);
            let label = &consumed_deadline["截止".len()..];
            let after = rest_trim.strip_prefix(label).unwrap_or("").trim_start();
            if let Some((ms, consumed)) = parse_time_token(after, &day)
                && after.starts_with(consumed.as_str())
            {
                deadline_with_time = Some(ms);
                deadline_day = None;
                text = text.replacen(&consumed, " ", 1);
                summary.push("截止时刻".into());
            } else if let Some((hour, word)) = after
                .strip_prefix("上午")
                .map(|_| (9, "上午"))
                .or_else(|| after.strip_prefix("下午").map(|_| (14, "下午")))
            {
                deadline_with_time = at_local_time(&day, hour, 0);
                deadline_day = None;
                text = text.replacen(word, " ", 1);
                summary.push("截止时刻".into());
            } else {
                summary.push(format!("截止 {day}"));
            }
        }
    }

    let mut due_day = None;
    let mut due_with_time = None;

    // date tokens
    if text.contains("今天") {
        due_day = Some(today.clone());
        text = text.replace("今天", " ");
        summary.push("今天".into());
    } else if text.contains("明天") {
        due_day = add_local_days(&today, 1);
        text = text.replace("明天", " ");
        summary.push("明天".into());
    } else if let Some((label, wd)) = Regex::new(r"下周([日天一二三四五六])")
        .ok()
        .and_then(|re| re.captures(&text))
        .and_then(|caps| {
            let label = caps.get(0)?.as_str().to_string();
            let ch = caps.get(1)?.as_str().chars().next()?;
            weekday_num(ch).map(|wd| (label, wd))
        })
    {
        due_day = next_weekday(&today, wd).and_then(|d| add_local_days(&d, 7));
        text = text.replacen(&label, " ", 1);
        summary.push(label);
    } else if text.contains("周五") || text.contains("星期五") {
        due_day = next_weekday(&today, 5);
        text = text.replace("星期五", " ").replace("周五", " ");
        summary.push("周五".into());
    } else if let Some((day, c)) = parse_month_day_token(&text, &today) {
        due_day = Some(day);
        text = text.replacen(&c, " ", 1);
        summary.push(due_day.clone().unwrap());
    }

    let day_for_time = due_day.clone().unwrap_or_else(|| today.clone());
    if let Some((ms, consumed)) = parse_time_token(&text, &day_for_time) {
        due_with_time = Some(ms);
        due_day = None;
        text = text.replacen(&consumed, " ", 1);
        summary.push("时刻".into());
    } else if text.contains("上午") {
        if let Some(ms) = at_local_time(&day_for_time, 9, 0) {
            due_with_time = Some(ms);
            due_day = None;
            text = text.replace("上午", " ");
            summary.push("上午".into());
        }
    } else if text.contains("下午") {
        if let Some(ms) = at_local_time(&day_for_time, 14, 0) {
            due_with_time = Some(ms);
            due_day = None;
            text = text.replace("下午", " ");
            summary.push("下午".into());
        }
    }

    let mut remind_option = ReminderOptionId::None;
    let mut remind_at = None;
    let mut deadline_remind_at = None;
    if let Some(caps) = REMIND_RE.captures(&text) {
        let mins: i64 = caps.get(1).unwrap().as_str().parse().unwrap_or(0);
        remind_option = match mins {
            5 => ReminderOptionId::M5,
            10 => ReminderOptionId::M10,
            15 => ReminderOptionId::M15,
            30 => ReminderOptionId::M30,
            60 => ReminderOptionId::H1,
            _ => ReminderOptionId::None,
        };
        text = REMIND_RE.replace(&text, " ").to_string();
        if let Some(due) = due_with_time {
            remind_at = shift_remind_at(due, remind_option);
        } else if let Some(due) = deadline_with_time {
            deadline_remind_at = shift_remind_at(due, remind_option);
        }
        if remind_option != ReminderOptionId::None {
            summary.push(format!("提前{mins}分钟"));
        }
    }

    let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let project_id = if project_title.is_some() {
        None
    } else {
        Some(INBOX_PROJECT_ID.to_string())
    };

    let _ = remind_option_to_milliseconds(remind_option);

    QuickCaptureResult {
        title: if title.is_empty() {
            input.trim().to_string()
        } else {
            title
        },
        project_title,
        project_id,
        due_day,
        due_with_time,
        deadline_day,
        deadline_with_time,
        deadline_remind_at,
        remind_option,
        remind_at,
        summary,
    }
}
