use super::{NotificationKind, NotificationStatus};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppNotification {
    pub id: String,
    pub kind: NotificationKind,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub ref_type: Option<String>,
    #[serde(default)]
    pub ref_id: Option<String>,
    pub fire_at: i64,
    pub status: NotificationStatus,
    #[serde(default)]
    pub snooze_until: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}
