//! 快速捕获的日期、时刻与星期记号。

use crate::date::{add_local_days, at_local_time, parse_local_day};
use chrono::Datelike;
use regex::Regex;
use std::sync::LazyLock;

pub(super) static PROJECT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"#([^\s#]+)").unwrap());
pub(super) static REMIND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"提前\s*(\d+)\s*分钟").unwrap());
pub(super) static TIME_HM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(上午|下午)?\s*(\d{1,2})[:：](\d{2})").unwrap());
pub(super) static TIME_CN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(上午|下午)?\s*(\d{1,2})\s*点(半|(\d{1,2})\s*分?)?").unwrap());
pub(super) static MD_CN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d{1,2})月(\d{1,2})日").unwrap());
pub(super) static MD_DOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<pre>^|[^\d])(?P<m>\d{1,2})[./\-](?P<d>\d{1,2})\s*(?P<hao>号)?").unwrap()
});

pub(super) fn weekday_num(ch: char) -> Option<u32> {
    match ch {
        '日' | '天' => Some(0),
        '一' => Some(1),
        '二' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        _ => None,
    }
}

pub(super) fn next_weekday(from_day: &str, weekday: u32) -> Option<String> {
    let start = parse_local_day(from_day)?;
    let current = start.weekday().num_days_from_sunday();
    let mut delta = (weekday + 7 - current) % 7;
    if delta == 0 {
        delta = 7;
    }
    add_local_days(from_day, delta as i64)
}

pub(super) fn parse_time_token(text: &str, day: &str) -> Option<(i64, String)> {
    if let Some(hm) = TIME_HM.find(text) {
        let caps = TIME_HM.captures(hm.as_str())?;
        let mut hour: u32 = caps.get(2)?.as_str().parse().ok()?;
        let minute: u32 = caps.get(3)?.as_str().parse().ok()?;
        if caps.get(1).map(|m| m.as_str()) == Some("下午") && hour < 12 {
            hour += 12;
        }
        if caps.get(1).map(|m| m.as_str()) == Some("上午") && hour == 12 {
            hour = 0;
        }
        if hour > 23 || minute > 59 {
            return None;
        }
        let ms = at_local_time(day, hour, minute)?;
        return Some((ms, hm.as_str().to_string()));
    }
    if let Some(cn) = TIME_CN.find(text) {
        let caps = TIME_CN.captures(cn.as_str())?;
        let mut hour: u32 = caps.get(2)?.as_str().parse().ok()?;
        if caps.get(1).map(|m| m.as_str()) == Some("下午") && hour < 12 {
            hour += 12;
        }
        if caps.get(1).map(|m| m.as_str()) == Some("上午") && hour == 12 {
            hour = 0;
        }
        let mut minute = 0u32;
        if caps.get(3).map(|m| m.as_str()) == Some("半") {
            minute = 30;
        } else if let Some(m) = caps.get(4) {
            minute = m.as_str().parse().ok()?;
        }
        if hour > 23 || minute > 59 {
            return None;
        }
        let ms = at_local_time(day, hour, minute)?;
        return Some((ms, cn.as_str().to_string()));
    }
    None
}

pub(super) fn parse_month_day_token(text: &str, today: &str) -> Option<(String, String)> {
    if let Some(md) = MD_CN.captures(text) {
        let month: u32 = md.get(1)?.as_str().parse().ok()?;
        let date: u32 = md.get(2)?.as_str().parse().ok()?;
        if !(1..=12).contains(&month) || !(1..=31).contains(&date) {
            return None;
        }
        let y: i32 = today[..4].parse().ok()?;
        return Some((
            format!("{y:04}-{month:02}-{date:02}"),
            md.get(0)?.as_str().to_string(),
        ));
    }
    if let Some(dotted) = MD_DOT.captures(text) {
        let month: u32 = dotted.name("m")?.as_str().parse().ok()?;
        let date: u32 = dotted.name("d")?.as_str().parse().ok()?;
        if !(1..=12).contains(&month) || !(1..=31).contains(&date) {
            return None;
        }
        let full = dotted.get(0)?.as_str();
        let after_start = dotted.get(0)?.end();
        let after = &text[after_start..];
        if dotted.name("hao").is_none()
            && after
                .chars()
                .next()
                .is_some_and(|c| "小时分个万人千百天年周块钱元份两斤".contains(c))
        {
            return None;
        }
        let y: i32 = today[..4].parse().ok()?;
        let consumed = if dotted.name("pre").map(|m| m.as_str()) == Some("") {
            full.to_string()
        } else {
            // drop the non-digit prefix from consumed
            full.chars().skip(1).collect()
        };
        return Some((format!("{y:04}-{month:02}-{date:02}"), consumed));
    }
    None
}
