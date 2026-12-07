// SPDX-License-Identifier: GPL-2.0-or-later
use day_part_background as work;
use day_part_local_notify::{Channel, Importance, NotifId, Notification};
use day_part_permissions::{Permission, Status};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const TASK: &str = "fleet.publisher.refresh";
const CHANNEL: &str = "fleet.unread";
const BADGE: NotifId = NotifId(417);
const BADGE_TITLE: &str = "news.badge.title";
const BADGE_LOCALE: &str = "news.badge.locale";
static LATEST_COUNT: Mutex<u32> = Mutex::new(0);

work::register_task!("fleet.publisher.refresh", execute);

fn execute(ctx: work::Context) -> work::Outcome {
    if super::run(|| ctx.is_cancelled()) {
        work::Outcome::Success
    } else {
        work::Outcome::Retry
    }
}

pub fn schedule(seconds: u64) {
    static SCHEDULING: futures_util::lock::Mutex<()> = futures_util::lock::Mutex::new(());
    static REQUESTED: AtomicU64 = AtomicU64::new(0);
    REQUESTED.store(seconds, Ordering::Release);
    day::task(async move {
        let _guard = SCHEDULING.lock().await;
        let seconds = REQUESTED.load(Ordering::Acquire);
        // Replacing a periodic work request restarts its clock. Keep the last successful
        // interval outside Android backups so a restored app still registers its own job.
        let marker = day::storage::cache_dir().map(|dir| dir.join("publisher-schedule"));
        let interval = seconds.to_string();
        if let Some(path) = marker.clone() {
            let previous = day_async::spawn_blocking(move || std::fs::read_to_string(path)).await;
            if matches!(previous, Ok(Ok(value)) if value == interval) {
                return;
            }
        }
        let result = if seconds == 0 {
            work::cancel(TASK).await
        } else {
            let mut request = work::Schedule::new(TASK);
            request.requires_network = true;
            request.interval_secs = Some(seconds);
            work::schedule(&request).await
        };
        let _ = day_async::spawn_blocking(move || {
            let (status, detail) = match result {
                Ok(()) => {
                    if let Some(path) = marker {
                        let _ = std::fs::write(path, interval);
                    }
                    ("completed", String::new())
                }
                Err(error) => ("error", error.to_string()),
            };
            daynews_core::activity::record("schedule", "", status, &detail);
        })
        .await;
    });
}

pub fn configure_badge(enabled: bool) {
    let title = crate::res::str::badge_notification_title().format();
    day::prefs::set(BADGE_TITLE, &title);
    day::prefs::set(BADGE_LOCALE, &day::locale().get_untracked());
    Channel::new(CHANNEL, Importance::Low)
        .name(title)
        .sound(false)
        .register();
    if enabled && day_part_permissions::status(Permission::Notifications) == Status::Prompt {
        day_part_permissions::request(Permission::Notifications, |status| {
            if status == Status::Granted {
                restore_badge();
            }
        });
    }
}

pub(super) fn restore_badge() {
    let latest = LATEST_COUNT.lock().unwrap_or_else(|e| e.into_inner());
    publish_badge(*latest);
}

pub fn badge(count: u32) {
    let mut latest = LATEST_COUNT.lock().unwrap_or_else(|e| e.into_inner());
    *latest = count;
    publish_badge(count);
}

fn publish_badge(count: u32) {
    if count == 0 {
        day_part_local_notify::cancel(BADGE);
    } else if let Some(title) = day::prefs::get(BADGE_TITLE) {
        // Android associates the launcher's badge with an active notification. Reuse its ID
        // to update one silent notification as the unread count changes.
        let mut notification = Notification::new(title);
        if let Some(locale) = day::prefs::get(BADGE_LOCALE) {
            // Launchers such as Pixel Launcher draw a dot. Their long-press preview still
            // displays the localized count from the notification.
            notification = notification.body(day::format_decimal_in(&locale, count.into(), 0));
        }
        let _ = notification
            .channel(CHANNEL)
            .badge(count.min(i32::MAX as u32))
            .id(BADGE)
            .post();
    }
}
