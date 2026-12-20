// SPDX-License-Identifier: GPL-2.0-or-later
//! The worker and store only publish numerical observations. A single UI timer
//! coalesces bursts and keeps elapsed time moving during slow network calls.
use super::{Replica, adapter, diagnostics::RecordingStore, status};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    #[default]
    Preparing,
    Listing,
    Folder,
    Membership,
    Snapshots,
    History,
    Downloading,
    Applying,
    Reconciling,
    Uploading,
    Publishing,
    Cleanup,
    Finalizing,
    Reading,
    Writing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub stage: Stage,
    pub completed: usize,
    pub total: Option<usize>,
    pub elapsed: u64,
    pub remaining: Option<u64>,
    pub operations: u64,
    pub sent: u64,
    pub received: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warnings {
    pub waiting: usize,
    pub held: usize,
    pub required_revision: u32,
    pub uploads_deferred: bool,
    pub downloads_deferred: bool,
    pub pending_deletions: usize,
    pub repaired_history: bool,
    pub compaction_capacity_limited: bool,
    pub interrupted: bool,
    pub counts_unavailable: bool,
}

impl Warnings {
    pub fn incomplete(&self) -> bool {
        self.waiting != 0
            || self.held != 0
            || self.uploads_deferred
            || self.downloads_deferred
            || self.interrupted
    }

    pub(super) fn from_report(r: &day_sync::SyncReport) -> Self {
        Self {
            waiting: r.waiting,
            held: r.held,
            required_revision: if r.held > 0 { r.required_revision } else { 0 },
            uploads_deferred: r.uploads_deferred,
            downloads_deferred: r.downloads_deferred,
            pending_deletions: r.pending_deletions,
            repaired_history: r.repaired_history,
            compaction_capacity_limited: r.compaction_capacity_limited,
            ..Self::default()
        }
    }
}

pub(super) struct Tracker {
    value: Progress,
    since: Instant,
    baseline: usize,
    last_advance: Instant,
}

impl Tracker {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            value: Progress::default(),
            since: now,
            baseline: 0,
            last_advance: now,
        }
    }

    fn update(&mut self, stage: Stage, done: usize, total: Option<usize>, now: Instant) {
        if self.value.stage != stage || done < self.value.completed {
            self.since = now;
            self.baseline = done;
        }
        if self.value.completed != done || self.value.stage != stage {
            self.last_advance = now;
        }
        self.value.stage = stage;
        self.value.completed = done;
        self.value.total = total;
    }

    #[cfg(sync_progress_api)]
    pub(super) fn observe(&mut self, event: day_sync::SyncProgress) {
        use day_sync::SyncStage as S;
        let stage = match event.stage {
            S::Listing => Stage::Listing,
            S::Membership => Stage::Membership,
            S::CheckingSnapshots => Stage::Snapshots,
            S::CheckingHistory => Stage::History,
            S::Downloading => Stage::Downloading,
            S::Applying => Stage::Applying,
            S::Reconciling => Stage::Reconciling,
            S::Uploading => Stage::Uploading,
            S::PublishingSnapshot => Stage::Publishing,
            S::CleaningUp => Stage::Cleanup,
            S::Finalizing => Stage::Finalizing,
            _ => Stage::Preparing,
        };
        self.update(stage, event.completed, event.total, Instant::now());
    }

    pub(super) fn operation(&mut self, method: &str) {
        // Older published engines expose store operations but no record plan.
        // Never count GETs as changes: verifying a PUT can also issue a GET.
        let stage = match method {
            "ensure_directory" => Stage::Folder,
            "list" => Stage::Listing,
            #[cfg(not(sync_progress_api))]
            "get" => Stage::Reading,
            #[cfg(not(sync_progress_api))]
            "delete" => Stage::Cleanup,
            #[cfg(not(sync_progress_api))]
            _ => Stage::Writing,
            #[cfg(sync_progress_api)]
            _ => return,
        };
        self.update(stage, 0, None, Instant::now());
    }

    pub(super) fn sample(&self, now: Instant, elapsed: Duration) -> Progress {
        let mut value = self.value;
        value.elapsed = elapsed.as_secs();
        let done = value.completed.saturating_sub(self.baseline);
        let left = value
            .total
            .unwrap_or_default()
            .saturating_sub(value.completed);
        let seconds = self.last_advance.duration_since(self.since).as_secs_f64();
        // Two observations, a measurable interval and fresh evidence. A stalled
        // operation must not leave a misleading countdown stuck at one second.
        if done >= 2 && left > 0 && seconds >= 0.5 {
            let per_item = seconds / done as f64;
            let idle = now
                .saturating_duration_since(self.last_advance)
                .as_secs_f64();
            if idle <= (4.0 * per_item).max(5.0) {
                value.remaining = Some((per_item * left as f64 - idle).ceil().max(1.0) as u64);
            }
        }
        value
    }
}

pub(super) async fn run(
    replica: &Replica,
    store: &RecordingStore<'_>,
) -> Result<day_sync::SyncReport, day_sync::Error> {
    #[cfg(sync_progress_api)]
    let sync =
        replica.sync_with_progress(store, day_sync::SyncOptions::default(), store.observer());
    #[cfg(not(sync_progress_api))]
    let sync = replica.sync(store);
    let monitor = async {
        let mut sampled = Instant::now();
        let mut operations = 0;
        #[cfg(not(sync_progress_api))]
        let mut uploads = Tracker::new();
        let mut pending = status().get_untracked().pending;
        #[cfg(not(sync_progress_api))]
        let initial = pending;
        loop {
            day_core::sleep(250).await;
            let value = store.progress();
            #[cfg(not(sync_progress_api))]
            let mut value = value;
            // Sample the indexed queue at most once a second while transferring.
            // No network requests, and no database polling while a request stalls.
            if sampled.elapsed().as_secs() >= 1
                && operations != value.operations
                && (pending != 0
                    || matches!(
                        value.stage,
                        Stage::Writing | Stage::Uploading | Stage::Reconciling
                    ))
            {
                if let Ok(count) = adapter::pending_uploads(replica).await {
                    pending = count;
                }
                sampled = Instant::now();
                operations = value.operations;
            }
            #[cfg(not(sync_progress_api))]
            if pending < initial
                && pending > 0
                && matches!(value.stage, Stage::Reading | Stage::Writing)
            {
                uploads.update(
                    Stage::Uploading,
                    (initial - pending) as usize,
                    Some(initial as usize),
                    Instant::now(),
                );
                let rate = uploads.sample(Instant::now(), Duration::ZERO);
                value.stage = rate.stage;
                value.completed = rate.completed;
                value.total = rate.total;
                value.remaining = rate.remaining;
            }
            if status().with_untracked(|s| s.progress != Some(value) || s.pending != pending) {
                status().update(|s| {
                    s.pending = pending;
                    s.progress = Some(value);
                });
            }
        }
    };
    futures_util::pin_mut!(sync, monitor);
    match futures_util::future::select(sync, monitor).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(_) => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_requires_progress_and_expires_on_stall_or_stage_change() {
        let mut t = Tracker::new();
        let start = Instant::now();
        let at = |n| start + Duration::from_secs(n);
        t.update(Stage::Downloading, 0, Some(12), start);
        t.update(Stage::Downloading, 1, Some(12), at(1));
        assert_eq!(t.sample(at(1), Duration::ZERO).remaining, None);
        t.update(Stage::Downloading, 2, Some(12), at(2));
        let p = t.sample(at(3), Duration::from_secs(11));
        assert_eq!((p.remaining, p.elapsed), (Some(9), 11));
        assert_eq!(t.sample(at(8), Duration::ZERO).remaining, None);
        t.update(Stage::Applying, 0, None, at(9));
        assert_eq!(t.sample(at(9), Duration::ZERO).remaining, None);
        t.update(Stage::Downloading, 10, Some(12), at(10));
        assert_eq!(t.sample(at(10), Duration::ZERO).remaining, None);
        t.update(Stage::Downloading, 12, Some(12), at(12));
        assert_eq!(t.sample(at(12), Duration::ZERO).remaining, None);
    }

    #[test]
    fn partial_results_are_kept_in_the_activity_log() {
        let r = day_sync::SyncReport {
            waiting: 5,
            held: 2,
            required_revision: 7,
            uploads_deferred: true,
            repaired_history: true,
            pending_deletions: 4,
            ..Default::default()
        };
        let expected = Warnings::from_report(&r);
        assert!(expected.incomplete());
        let (outcome, detail) = super::super::sync_activity(&Ok(r));
        assert_eq!(outcome, "warning");
        assert_eq!(serde_json::from_str::<Warnings>(&detail).unwrap(), expected);
        assert_eq!(
            super::super::sync_activity(&Ok(Default::default())).0,
            "completed"
        );
        assert!(
            !Warnings {
                pending_deletions: 1,
                ..Warnings::default()
            }
            .incomplete()
        );
    }
}
