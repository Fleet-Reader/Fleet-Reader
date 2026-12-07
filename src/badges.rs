// SPDX-License-Identifier: GPL-2.0-or-later
//! Publish the enabled feeds’ unread count as the device’s application badge.
use day::prelude::*;
use day_piece_settings::prelude::Pref;
pub static ENABLED: Pref<bool> = Pref::new(daynews_core::badge::ENABLED, || true);
thread_local! {
    static REVISION: Signal<u64> = Signal::new_in(day::reactive::Scope::root(), 0);
}
#[derive(Clone, Copy)]
pub struct IncludeFeed(pub u64);
impl Binding<bool> for IncludeFeed {
    fn read(&self) -> bool {
        REVISION.with(|r| r.track());
        self.peek()
    }
    fn peek(&self) -> bool {
        daynews_core::badge::included(self.0)
    }
    fn write(&self, value: bool) {
        daynews_core::badge::set_included(self.0, value);
        REVISION.with(|r| r.update(|v| *v = v.wrapping_add(1)));
    }
}
pub fn install() {
    Effect::new(|| {
        REVISION.with(|r| r.track());
        let state = daynews_core::state();
        if !state.loaded.get() {
            return;
        }
        let count = if ENABLED.get() {
            state.feeds.with(|feeds| {
                daynews_core::badge::included_count(feeds.iter().map(|f| (f.id, f.unread)))
            })
        } else {
            0
        };
        #[cfg(any(target_os = "ios", target_os = "android"))]
        crate::mobile::badge(count);
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        day::set_app_badge(&if count == 0 {
            day::AppBadge::None
        } else {
            day::AppBadge::Count(count)
        });
    });
}

#[cfg(all(
    test,
    feature = "mock",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
mod tests {
    use super::*;
    #[test]
    fn worker_counts_follow_persisted_badge_controls() {
        const PHASE: &str = "FLEET_TEST_BADGE_PHASE";
        // Two synthetic subscriptions simulate the sidebar presented by a cold worker.
        let feeds = [(1, 4), (2, 7)];
        if let Ok(phase) = std::env::var(PHASE) {
            let feed = IncludeFeed(1);
            match phase.as_str() {
                "exclude" => {
                    assert!(ENABLED.get());
                    assert!(feed.peek());
                    assert_eq!(daynews_core::badge::count(feeds), 11);
                    feed.write(false);
                    assert_eq!(daynews_core::badge::count(feeds), 7);
                }
                "disable" => {
                    assert!(!feed.peek());
                    assert_eq!(daynews_core::badge::count(feeds), 7);
                    ENABLED.set(false);
                }
                "restore" => {
                    assert!(!ENABLED.get());
                    assert_eq!(daynews_core::badge::count(feeds), 0);
                    ENABLED.set(true);
                    feed.write(true);
                }
                "included" => {
                    assert!(ENABLED.get());
                    assert!(feed.peek());
                    assert_eq!(daynews_core::badge::count(feeds), 11);
                    assert_eq!(
                        daynews_core::badge::count([(1, i64::MAX), (2, -1)]),
                        u32::MAX
                    );
                }
                _ => panic!("unknown fixture phase"),
            }
            day::reactive::flush_sync();
            return;
        }
        let preferences = crate::test_prefs::PreferenceTest::new(daynews_core::badge::ENABLED);
        for phase in ["exclude", "disable", "restore", "included"] {
            let output = preferences
                .child("badges::tests::worker_counts_follow_persisted_badge_controls")
                .env(PHASE, phase)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{phase}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
