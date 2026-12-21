// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use daynews_db::background::FeedAttempt;
use futures_util::stream::StreamExt;
use std::cell::Cell;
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
    // Android's network-constrained worker can outlive a short UIKit refresh.
    // Always honor the OS cancellation token, including during the sync head start.
    let budget = if cfg!(target_os = "android") { 60 } else { 23 };
    let deadline = Instant::now() + Duration::from_secs(budget);
    crate::activity::record("background", "", "started", "");
    let cancelled = &cancelled;
    let work = webdav::background_session(|worker, replica| async move {
        let last_badge = Cell::new(None);
        let publish_badge = async || {
            let counts = worker
                .read(|c| {
                    Db {
                        container: c.clone(),
                    }
                    .subscribed_unread()
                })
                .await?;
            let count = crate::badge::count(counts);
            if last_badge.replace(Some(count)) != Some(count) {
                badge(count);
            }
            Ok::<_, DbError>(())
        };
        let sync = async {
            match replica {
                Some(replica) => webdav::background_sync(replica, false).await,
                None => Ok(false),
            }
        };
        let completed = futures_lite::future::or(
            async {
                until(deadline, cancelled).await;
                None
            },
            sync_then_fetch(
                sync,
                until(Instant::now() + Duration::from_secs(6), cancelled),
                publish_badge(),
                poll_feeds(worker.clone(), fixed_seconds),
                || cancelled() || Instant::now() >= deadline,
            ),
        )
        .await;
        publish_badge().await?;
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
            crate::activity::record(
                "background",
                "",
                "error",
                &crate::activity::database_detail(&e),
            );
            BackgroundResult::Retry
        }
        Ok(None) => {
            crate::activity::record("background", "", "expired", "");
            BackgroundResult::Retry
        }
    }
}

/// Start with read flags. If WebDAV is slow, keep polling it alongside publishers
/// instead of spending the entire wake on a single server. Both paths share the
/// database worker, which applies retained flags when articles arrive in either order.
async fn sync_then_fetch(
    sync: impl Future<Output = Result<bool, DbError>>,
    head_start: impl Future<Output = ()>,
    badge: impl Future<Output = Result<(), DbError>>,
    feeds: impl Future<Output = Result<(), DbError>>,
    expired: impl Fn() -> bool,
) -> Option<Result<(), DbError>> {
    use futures_util::future::{Either, join, select};
    let apply = async {
        if sync.await? {
            badge.await?;
        }
        Ok(())
    };
    futures_util::pin_mut!(apply, head_start);
    match select(apply, head_start).await {
        _ if expired() => None,
        Either::Left((result, _)) => Some(result.and(feeds.await)),
        Either::Right(((), pending)) => {
            let (result, fetched) = join(pending, feeds).await;
            Some(result.and(fetched))
        }
    }
}

/// Flush a foreground actor's durable outbox while UIKit briefly extends its lifetime.
pub fn background_sync_pending(cancelled: impl Fn() -> bool) -> BackgroundResult {
    let work = async {
        if let Some(replica) = webdav::pending_replica().await {
            webdav::background_sync(replica, true).await.map(|_| ())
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
        crate::activity::record(
            "background_fetch",
            &title,
            "error",
            &crate::activity::database_detail(&error),
        );
        return Err(error);
    }
    crate::activity::record("background_fetch", &title, outcome, &detail);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::{block_on, poll_once, ready};
    use std::pin::pin;

    #[test]
    fn pending_sync_blocks_feeds_then_publishes_the_badge_before_fetching() {
        block_on(async {
            let (finish_sync, waiting) = day_async::oneshot();
            let events = RefCell::new(Vec::new());
            let mut run = pin!(sync_then_fetch(
                async {
                    events.borrow_mut().push("sync started");
                    waiting.await.unwrap();
                    events.borrow_mut().push("read flags applied");
                    Ok(true)
                },
                std::future::pending(),
                async {
                    events.borrow_mut().push("badge");
                    Ok(())
                },
                async {
                    events.borrow_mut().push("publisher");
                    Ok(())
                },
                || false,
            ));
            assert!(poll_once(run.as_mut()).await.is_none());
            assert_eq!(*events.borrow(), ["sync started"]);
            finish_sync.send(());
            run.await.unwrap().unwrap();
            assert_eq!(
                *events.borrow(),
                ["sync started", "read flags applied", "badge", "publisher"]
            );
        });
    }

    #[test]
    fn slow_sync_continues_while_publishers_make_progress() {
        block_on(async {
            let (tx, rx) = day_async::oneshot();
            let events = RefCell::new(Vec::new());
            let result = sync_then_fetch(
                async {
                    events.borrow_mut().push("sync");
                    rx.await.unwrap();
                    Ok(true)
                },
                ready(()),
                async {
                    events.borrow_mut().push("badge");
                    Ok(())
                },
                async {
                    events.borrow_mut().push("feeds");
                    tx.send(());
                    Ok(())
                },
                || false,
            )
            .await;
            result.unwrap().unwrap();
            assert_eq!(*events.borrow(), ["sync", "feeds", "badge"]);
        });
    }

    #[test]
    fn skipped_or_failed_sync_releases_feeds_and_preserves_the_outcome() {
        for fail in [false, true] {
            let sync = if fail {
                Err(DbError::driver("synthetic failure"))
            } else {
                Ok(false)
            };
            let fetched = Cell::new(false);
            let result = block_on(sync_then_fetch(
                ready(sync),
                std::future::pending(),
                async { panic!("no completed sync to publish") },
                async {
                    fetched.set(true);
                    Ok(())
                },
                || false,
            ));
            assert!(fetched.get());
            assert_eq!(result.unwrap().is_err(), fail);
        }
    }

    #[test]
    fn expiry_between_phases_leaves_publishers_for_a_later_wake() {
        let badge_published = Cell::new(false);
        let result = block_on(sync_then_fetch(
            ready(Ok(true)),
            std::future::pending(),
            async {
                badge_published.set(true);
                Ok(())
            },
            async { panic!("publisher started after expiry") },
            || badge_published.get(),
        ));
        assert!(badge_published.get());
        assert!(result.is_none());
    }
}
