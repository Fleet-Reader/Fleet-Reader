// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use daynews_db::background::FeedAttempt;
use futures_util::stream::StreamExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundResult {
    Completed,
    Retry,
}

/// Run on the OS worker after process initialization. Both transports share a deadline
/// measured from entry, reserving time to publish the badge and close a cold database.
pub fn background_refresh(
    fixed_seconds: Option<i64>,
    cancelled: impl Fn() -> bool,
    badge: impl Fn(u32),
) -> BackgroundResult {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return BackgroundResult::Completed;
    }
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Release);
        }
    }
    let _running = Running;
    if cancelled() {
        return BackgroundResult::Retry;
    }
    let deadline = Instant::now() + Duration::from_secs(23);
    crate::activity::record("background", "", "started", "");
    let cancelled = &cancelled;
    let work = webdav::background_session(|worker, replica| async move {
        let poll = poll_feeds(worker.clone(), fixed_seconds);
        let sync = async {
            if let Some(replica) = replica {
                webdav::background_sync(replica, false).await
            } else {
                Ok(())
            }
        };
        let completed = futures_lite::future::race(
            async {
                let (poll, sync) = futures_lite::future::zip(poll, sync).await;
                Some(poll.and(sync))
            },
            async {
                until(deadline, cancelled).await;
                None
            },
        )
        .await;
        let counts = worker
            .read(|c| {
                Db {
                    container: c.clone(),
                }
                .subscribed_unread()
            })
            .await?;
        badge(crate::badge::count(counts));
        Ok(completed)
    });
    // A cold launch can also wait for a database migration, the foreground session, or its
    // worker queue. Cap that wait separately from the network budget and normal cleanup.
    let result = futures_lite::future::block_on(futures_lite::future::race(work, async {
        until(deadline + Duration::from_secs(4), cancelled).await;
        Ok(None)
    }));
    match result {
        Ok(Some(Ok(()))) => {
            crate::activity::record("background", "", "completed", "");
            BackgroundResult::Completed
        }
        Ok(Some(Err(e))) | Err(e) => {
            crate::activity::record("background", "", "error", &format!("db.{:?}", e.kind));
            BackgroundResult::Retry
        }
        Ok(None) => {
            crate::activity::record("background", "", "expired", "");
            BackgroundResult::Retry
        }
    }
}

/// Flush a foreground actor's durable outbox while UIKit briefly extends its lifetime.
pub fn background_sync_pending(cancelled: impl Fn() -> bool) -> BackgroundResult {
    let work = async {
        if let Some(replica) = webdav::pending_replica().await {
            webdav::background_sync(replica, true).await
        } else {
            Ok(())
        }
    };
    let end = Instant::now() + Duration::from_secs(15);
    futures_lite::future::block_on(futures_lite::future::race(
        async {
            if work.await.is_ok() {
                BackgroundResult::Completed
            } else {
                BackgroundResult::Retry
            }
        },
        async {
            until(end, &cancelled).await;
            crate::activity::record("exit_sync", "", "expired", "");
            BackgroundResult::Retry
        },
    ))
}
async fn until(deadline: Instant, cancelled: &impl Fn() -> bool) {
    while !cancelled() && Instant::now() < deadline {
        let (tx, rx) = day_async::oneshot();
        day_async::schedule(Duration::from_millis(150), move || tx.send(()));
        let _ = rx.await;
    }
}

async fn poll_feeds(worker: DatabaseWorker, fixed: Option<i64>) -> Result<(), DbError> {
    let (run, candidates) = worker
        .read(move |c| {
            let db = Db {
                container: c.clone(),
            };
            let run = db.next_background_run()?;
            Ok((
                run,
                db.background_candidates(run, daynews_time::now_unix(), fixed)?,
            ))
        })
        .await?;
    let mut requests = futures_util::stream::iter(candidates)
        .map(|id| fetch(worker.clone(), id, run, fixed))
        .buffer_unordered(FETCH_SLOTS.len());
    while let Some(result) = requests.next().await {
        result?;
    }
    Ok(())
}

async fn fetch(
    worker: DatabaseWorker,
    id: u64,
    run: i64,
    fixed: Option<i64>,
) -> Result<(), DbError> {
    let Some(_lease) = FeedLease::try_claim(id) else {
        return Ok(());
    };
    let _slot = fetch_slot().await;
    let target = worker
        .write(move |c| {
            Db {
                container: c.clone(),
            }
            .claim_background_feed(id, run, daynews_time::now_unix(), fixed)
        })
        .await?;
    let Some(FeedAttempt {
        url, title, cache, ..
    }) = target
    else {
        return Ok(());
    };
    crate::activity::record("background_fetch", &title, "started", "");
    let (validators, fingerprint) = if cache.needs_publication_sample {
        (daynews_feed::CacheValidators::default(), None)
    } else {
        (
            daynews_feed::CacheValidators {
                etag: cache.etag,
                last_modified: cache.last_modified,
            },
            cache.body_hash,
        )
    };
    let result = daynews_feed::fetch_cached_with_progress(
        &url,
        &validators,
        fingerprint.as_deref(),
        |_, _| {},
    )
    .await;
    let (outcome, detail) = fetch_outcome(&result);
    if let Err(error) = apply_update(worker, id, url, result).await {
        crate::activity::record("background_fetch", &title, "error", "db.write");
        return Err(error);
    }
    crate::activity::record("background_fetch", &title, outcome, &detail);
    Ok(())
}
