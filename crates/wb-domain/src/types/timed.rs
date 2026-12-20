use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimedSchedulePreset {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimedIntervalUnit {
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimedSchedule {
    Once {
        at: i64,
    },
    Preset {
        preset: TimedSchedulePreset,
        #[serde(rename = "atTime")]
        at_time: String,
    },
    Custom {
        every: i64,
        unit: TimedIntervalUnit,
        #[serde(rename = "atTime")]
        at_time: String,
        #[serde(rename = "endMode", default)]
        end_mode: EndMode,
        #[serde(rename = "endDate", default)]
        end_date: Option<String>,
        /// Wall clock of `end_date`. Missing values keep the previous end-of-day cutoff.
        #[serde(rename = "endTime", default)]
        end_time: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EndMode {
    #[default]
    Never,
    OnDate,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimedTask {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub schedule: Option<TimedSchedule>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub last_run_at: Option<i64>,
    #[serde(default)]
    pub next_run_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimedRunOutcome {
    Executed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimedRunRecord {
    pub id: String,
    pub task_id: String,
    pub ran_at: i64,
    pub status: TimedRunOutcome,
}

fn default_true() -> bool {
    true
}
