// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{
    badges,
    refresh_schedule::{REFRESH, Refresh},
};
use day_piece_settings::PrefValue;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "android")]
use android as platform;
#[cfg(target_os = "ios")]
use ios as platform;
pub use platform::badge;

pub fn install() {
    #[cfg(target_os = "android")]
    day::on_lifecycle(day::Lifecycle::DidBecomeActive, android::restore_badge);
    platform::configure_badge(badges::ENABLED.get_untracked());
    badges::ENABLED.watch(|on| platform::configure_badge(*on));
    schedule(REFRESH.get_untracked());
    REFRESH.watch(|mode| schedule(*mode));
}
fn schedule(mode: Refresh) {
    let seconds = match mode {
        Refresh::Manual => 0,
        // Wakes check eligibility. Each publisher and WebDAV keep their own cadence.
        Refresh::Automatic => 15 * 60,
        _ => mode.minutes() * 60,
    };
    platform::schedule(seconds);
}
fn run(cancelled: impl Fn() -> bool) -> bool {
    // Read the persisted setting on cold launch without constructing UI-thread preferences.
    let mode = day::prefs::get(REFRESH.key())
        .and_then(|s| Refresh::decode(&s))
        .unwrap_or(Refresh::Automatic);
    let fixed = match mode {
        Refresh::Manual => return true,
        Refresh::Automatic => None,
        fixed => Some((fixed.minutes() * 60) as i64),
    };
    daynews_core::background_refresh(fixed, cancelled, badge)
        == daynews_core::BackgroundResult::Completed
}
