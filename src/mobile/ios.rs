// SPDX-License-Identifier: GPL-2.0-or-later
use std::sync::atomic::{AtomicU64, Ordering};

unsafe extern "C" {
    fn fleet_ios_register();
    fn fleet_ios_schedule(seconds: u64);
    fn fleet_ios_badge(count: u32);
    fn fleet_ios_badge_permission();
}

#[day_process::linkme::distributed_slice(day_process::services::SERVICES)]
#[linkme(crate = day_process::linkme)]
static SERVICE: day_process::services::Service = day_process::services::Service {
    name: "fleet-refresh",
    // SAFETY: UIKit initializes process services on the main thread, during app launch.
    initialize: || unsafe { fleet_ios_register() },
};

// UIKit may deliver an expired job's completion after starting the next one. A generation
// gives each expiration handler ownership of exactly the worker it was created to cancel.
static REFRESH: AtomicU64 = AtomicU64::new(0);
static FLUSH: AtomicU64 = AtomicU64::new(0);

fn generation(flush: bool) -> &'static AtomicU64 {
    if flush { &FLUSH } else { &REFRESH }
}

#[unsafe(no_mangle)]
extern "C" fn fleet_ios_begin(flush: bool) -> u64 {
    generation(flush)
        .fetch_add(1, Ordering::AcqRel)
        .wrapping_add(1)
}

#[unsafe(no_mangle)]
extern "C" fn fleet_ios_expire(flush: bool, token: u64) {
    let _ = generation(flush).compare_exchange(
        token,
        token.wrapping_add(1),
        Ordering::AcqRel,
        Ordering::Acquire,
    );
}

#[unsafe(no_mangle)]
extern "C" fn fleet_ios_execute(flush: bool, token: u64) -> bool {
    let cancelled = || generation(flush).load(Ordering::Acquire) != token;
    if flush {
        daynews_core::background_sync_pending(cancelled)
            == daynews_core::BackgroundResult::Completed
    } else {
        super::run(cancelled)
    }
}

#[unsafe(no_mangle)]
extern "C" fn fleet_ios_schedule_event(error: i64) {
    if error == 0 {
        daynews_core::activity::record("schedule", "", "completed", "");
    } else {
        daynews_core::activity::record(
            "schedule",
            "",
            "error",
            &format!("BGTaskScheduler {error}"),
        );
    }
}

pub fn schedule(seconds: u64) {
    // SAFETY: Swift consumes the scalar and serializes scheduling on the main queue.
    unsafe { fleet_ios_schedule(seconds) };
}
pub fn badge(count: u32) {
    // SAFETY: the Swift function takes a scalar and accepts worker-thread calls.
    unsafe { fleet_ios_badge(count) };
}
pub fn configure_badge(enabled: bool) {
    if enabled {
        // SAFETY: called during foreground preference installation or change.
        unsafe { fleet_ios_badge_permission() };
    }
}
