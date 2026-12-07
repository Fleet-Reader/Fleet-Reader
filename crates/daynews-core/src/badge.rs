// SPDX-License-Identifier: GPL-2.0-or-later
//! Device-local badge preferences used by both the live library and a cold background worker.
use day_part_preferences::PrefValue;
use std::collections::BTreeSet;

pub const ENABLED: &str = "news.badge.enabled";
const EXCLUDED: &str = "news.badge.excluded_feeds";

fn excluded() -> BTreeSet<u64> {
    day_part_preferences::get(EXCLUDED)
        .unwrap_or_default()
        .split(',')
        .filter_map(|id| id.parse().ok())
        .collect()
}

pub fn included(feed: u64) -> bool {
    !excluded().contains(&feed)
}

/// Called on the UI thread. A worker only reads this set.
pub fn set_included(feed: u64, included: bool) {
    let mut ids = excluded();
    let changed = if included {
        ids.remove(&feed)
    } else {
        ids.insert(feed)
    };
    if changed {
        let value = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        day_part_preferences::set(EXCLUDED, &value);
    }
}

/// The headless worker has no reactive preferences or live sidebar.
pub fn count(feeds: impl IntoIterator<Item = (u64, i64)>) -> u32 {
    let enabled = day_part_preferences::get(ENABLED)
        .and_then(|s| bool::decode(&s))
        .unwrap_or(true);
    if enabled { included_count(feeds) } else { 0 }
}

pub fn included_count(feeds: impl IntoIterator<Item = (u64, i64)>) -> u32 {
    let skip = excluded();
    feeds
        .into_iter()
        .filter(|(id, _)| !skip.contains(id))
        .fold(0u32, |total, (_, unread)| {
            total.saturating_add(unread.clamp(0, i64::from(u32::MAX)) as u32)
        })
}
