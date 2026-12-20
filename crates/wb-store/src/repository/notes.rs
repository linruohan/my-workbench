//! 残留笔记与通知。

use super::*;

impl MemoryWorkbenchRepository {
    pub fn list_notes(&self) -> Vec<Note> {
        let mut v: Vec<_> = self.notes.values().cloned().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        v
    }

    pub fn upsert_note(&mut self, note: Note) {
        self.notes.insert(note.id.clone(), note);
        self.touch();
    }

    pub fn get_note(&self, id: &str) -> Option<&Note> {
        self.notes.get(id)
    }

    pub fn delete_note(&mut self, id: &str) -> bool {
        let removed = self.notes.remove(id).is_some();
        if removed {
            self.record_tombstone(TombstoneKind::Note, id);
            self.touch();
        }
        removed
    }

    pub fn create_note(&mut self, title: &str, body_md: &str) -> Note {
        let now = now_ms();
        let note = Note {
            id: create_id(now),
            project_id: None,
            title: title.to_string(),
            body_md: body_md.to_string(),
            created_at: now,
            updated_at: now,
        };
        self.upsert_note(note.clone());
        note
    }

    pub fn list_notifications(&self) -> Vec<AppNotification> {
        self.notifications.clone()
    }

    /// Count that the title-bar bell needs. Cloning every notification (with
    /// body text) on each redraw was the whole cost of the header.
    pub fn unread_count(&self) -> usize {
        self.notifications
            .iter()
            .filter(|n| {
                matches!(
                    n.status,
                    NotificationStatus::Pending | NotificationStatus::Delivered
                )
            })
            .count()
    }

    /// Hard cap so a long-lived install does not grow into tens of thousands of
    /// notifications — every open of the panel then clones all of them.
    pub fn trim_notifications(&mut self) {
        const MAX: usize = 500;
        if self.notifications.len() <= MAX {
            return;
        }
        let mut excess = self.notifications.len() - MAX;
        // 先收掉已关闭的（旧 → 新），从末尾往前扫。
        let mut i = self.notifications.len();
        while excess > 0 && i > 0 {
            i -= 1;
            if self.notifications[i].status == NotificationStatus::Dismissed {
                self.notifications.remove(i);
                excess -= 1;
            }
        }
        while excess > 0 && !self.notifications.is_empty() {
            self.notifications.pop();
            excess -= 1;
        }
        self.touch();
    }

    /// Drop notifications that no longer earn their place: closed ones older
    /// than a week, and anything delivered more than a month ago.
    ///
    /// The count cap alone only bounds how many rows exist; a long-lived
    /// install still carried every dismissed notice forever, and each panel
    /// open cloned them. Returns how many rows were dropped so the caller can
    /// decide whether a redraw is needed.
    pub fn prune_notifications(&mut self, now: i64) -> usize {
        const DISMISSED_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
        const ANY_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
        let before = self.notifications.len();
        self.notifications.retain(|n| {
            // 旧数据没有 updated_at 时退回 created_at，避免被当成「很久以前」。
            let stamp = n.updated_at.max(n.created_at);
            let age = now.saturating_sub(stamp);
            match n.status {
                NotificationStatus::Dismissed | NotificationStatus::Acted => age < DISMISSED_TTL_MS,
                _ => age < ANY_TTL_MS,
            }
        });
        let removed = before - self.notifications.len();
        if removed > 0 {
            self.touch();
        }
        removed
    }

    pub fn push_notification(
        &mut self,
        kind: NotificationKind,
        title: &str,
        body: &str,
        ref_id: Option<&str>,
    ) -> AppNotification {
        let now = now_ms();
        let n = AppNotification {
            id: create_id(now),
            kind,
            title: title.into(),
            body: body.into(),
            // 目前只有任务提醒会带关联 id；把它标成 `task`，面板就能只对
            // 真正可打开的通知显示「打开」，Agent/系统通知不会误跳任务。
            ref_type: ref_id.map(|_| "task".to_string()),
            ref_id: ref_id.map(|s| s.to_string()),
            fire_at: now,
            status: NotificationStatus::Delivered,
            snooze_until: None,
            created_at: now,
            updated_at: now,
        };
        self.notifications.insert(0, n.clone());
        self.trim_notifications();
        self.touch();
        n
    }

    pub fn dismiss_notification(&mut self, id: &str) {
        if let Some(n) = self.notifications.iter_mut().find(|n| n.id == id) {
            n.status = NotificationStatus::Dismissed;
            n.snooze_until = None;
            n.updated_at = now_ms();
            self.touch();
        }
    }

    pub fn snooze_notification(&mut self, id: &str, until_ms: i64) {
        if let Some(n) = self.notifications.iter_mut().find(|n| n.id == id) {
            n.status = NotificationStatus::Snoozed;
            n.snooze_until = Some(until_ms);
            n.fire_at = until_ms;
            n.updated_at = now_ms();
            self.touch();
        }
    }

    /// Bring snoozed notifications back when their snooze window ends.
    pub fn wake_snoozed_notifications(&mut self, now: i64) -> usize {
        let mut woken = 0usize;
        for n in &mut self.notifications {
            if n.status == NotificationStatus::Snoozed
                && n.snooze_until.map(|t| t <= now).unwrap_or(true)
            {
                n.status = NotificationStatus::Delivered;
                n.snooze_until = None;
                n.updated_at = now;
                woken += 1;
            }
        }
        if woken > 0 {
            self.touch();
        }
        woken
    }

    pub fn dismiss_all_notifications(&mut self) {
        let now = now_ms();
        let mut changed = false;
        for n in &mut self.notifications {
            if !matches!(n.status, NotificationStatus::Dismissed) {
                n.status = NotificationStatus::Dismissed;
                n.updated_at = now;
                changed = true;
            }
        }
        if changed {
            self.touch();
        }
    }
}
