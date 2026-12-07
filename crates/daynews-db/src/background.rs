// SPDX-License-Identifier: GPL-2.0-or-later
//! Claim a feed in a committed write before its request. Attempts survive expiry or process death.
use super::{Db, DbError, FeedCache, Value};

pub struct FeedAttempt {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub cache: FeedCache,
}

impl Db {
    /// Index the unread subset; a large archive of read articles should consume no wake time.
    pub fn subscribed_unread(&self) -> Result<Vec<(u64, i64)>, DbError> {
        let mut counts = Vec::new();
        self.container.try_with_connection(|c| {
            c.query(
                "SELECT a.feed,COUNT(*) FROM articles a JOIN feeds f ON f.id=a.feed
             WHERE a.is_read=0 AND f.unsubscribed=0 GROUP BY a.feed",
                &[],
                &mut |row| {
                    counts.push((
                        row.get(0).as_int().unwrap_or_default() as u64,
                        row.get(1).as_int().unwrap_or_default(),
                    ))
                },
            )
        })?;
        Ok(counts)
    }
    pub fn next_background_run(&self) -> Result<i64, DbError> {
        let mut run = 1;
        self.container.try_with_connection(|conn| {
            conn.query(
                "SELECT COALESCE(MAX(run),0)+1 FROM background_feed_attempts",
                &[],
                &mut |row| run = row.get(0).as_int().unwrap_or(0),
            )
        })?;
        Ok(run)
    }

    /// Rank once per wake. Favor feeds outside the most recent attempt groups first, then
    /// expected new articles since the last check. Ties preserve the user's sidebar order.
    pub fn background_candidates(
        &self,
        run: i64,
        now: i64,
        fixed: Option<i64>,
    ) -> Result<Vec<u64>, DbError> {
        let mut candidates = Vec::new();
        let query = format!(
            "SELECT f.id,COALESCE(a.run,0),f.publication_history,f.last_fetched_at
            {ELIGIBLE} ORDER BY f.position,f.id"
        );
        self.container.try_with_connection(|conn| {
            conn.query(&query, &parameters(run, now, fixed), &mut |row| {
                let id = row.get(0).as_int().unwrap_or_default() as u64;
                let group = row.get(1).as_int().unwrap_or_default();
                let history = row.get(2);
                let cadence = super::polling::expected_interval(history.as_text().ok(), now);
                let elapsed = row
                    .get(3)
                    .as_int()
                    .map_or(86400, |last| now.saturating_sub(last).max(0));
                let likelihood = elapsed.saturating_mul(1000) / cadence;
                candidates.push(((group, std::cmp::Reverse(likelihood)), id));
            })
        })?;
        candidates.sort_by_key(|&(rank, _)| rank);
        Ok(candidates.into_iter().map(|(_, id)| id).collect())
    }

    /// Recheck eligibility and durably record just this request, after acquiring an HTTP slot.
    /// If the process expires during the fetch, the next invocation will advance past it.
    pub fn claim_background_feed(
        &self,
        id: u64,
        run: i64,
        now: i64,
        fixed: Option<i64>,
    ) -> Result<Option<FeedAttempt>, DbError> {
        let mut target = None;
        let query =
            format!("SELECT f.feed_url,COALESCE(f.custom_title,f.title) {ELIGIBLE} AND f.id=?4");
        self.container.try_with_connection(|conn| {
            let mut args = parameters(run, now, fixed).to_vec();
            args.push(Value::Int(id as i64));
            conn.query(&query, &args, &mut |row| {
                target = Some((row.get(0).as_text().unwrap_or_default().to_owned(),
                               row.get(1).as_text().unwrap_or_default().to_owned()));
            })?;
            if target.is_some() {
                conn.execute("INSERT INTO background_feed_attempts(feed,run,attempted_at) VALUES(?,?,?)
                    ON CONFLICT(feed) DO UPDATE SET run=excluded.run,attempted_at=excluded.attempted_at",
                    &[Value::Int(id as i64), Value::Int(run), Value::Int(now)])?;
            }
            Ok(())
        })?;
        Ok(target.and_then(|(url, title)| {
            self.feed_cache(id).map(|cache| FeedAttempt {
                id,
                url,
                title,
                cache,
            })
        }))
    }
}

// Publisher Retry-After and the fifteen-minute attempt cooldown apply in both refresh modes.
const ELIGIBLE: &str = "FROM feeds f LEFT JOIN background_feed_attempts a ON a.feed=f.id
    WHERE NOT f.unsubscribed AND f.sync_account IS NULL
    AND (f.feed_url LIKE 'https://%' OR f.feed_url LIKE 'http://%')
    AND (f.retry_after IS NULL OR f.retry_after<=?1)
    AND (a.run IS NULL OR (a.run<?2 AND a.attempted_at<=?1-900))
    AND ((?3 IS NULL AND COALESCE(f.next_poll_at,0)<=?1)
      OR (?3 IS NOT NULL AND COALESCE(f.last_fetched_at,0)<=?1-?3))";

fn parameters(run: i64, now: i64, fixed: Option<i64>) -> [Value; 3] {
    [
        Value::Int(now),
        Value::Int(run),
        fixed.map_or(Value::Null, Value::Int),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Feed, FeedFields};
    use day_reactive::Binding;
    #[test]
    fn interrupted_claims_rotate_on_disk_and_respect_publisher_backoff() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let now = 2_000_000;
        let db = Db::open(&path).unwrap();
        let slow = db.add_feed("https://slow.invalid/feed", "Slow", None);
        let fast = db.add_feed("https://fast.invalid/feed", "Fast", None);
        let busy = db.add_feed("https://busy.invalid/feed", "Backoff", None);
        for (id, gap) in [(fast, 600), (slow, 86400), (busy, 60)] {
            let feed = db.container.get::<Feed>(id).unwrap();
            feed.publication_history()
                .write(Some(format!("{},{}", now - gap, now)));
            feed.last_fetched_at().write(Some(now - 7200));
        }
        db.set_feed_retry_after(busy, Some(now + 86400));
        db.container.save().unwrap();
        let run = db.next_background_run().unwrap();
        assert_eq!(
            db.background_candidates(run, now, None).unwrap(),
            [fast, slow]
        );
        assert!(
            db.claim_background_feed(fast, run, now, None)
                .unwrap()
                .is_some()
        );
        drop(db);
        let db = Db::open(&path).unwrap();
        let next = db.next_background_run().unwrap();
        assert!(next > run);
        assert_eq!(
            db.background_candidates(next, now + 1, None).unwrap(),
            [slow]
        );
        // Once the cooldown expires the older attempt group still goes first.
        assert_eq!(
            db.background_candidates(next, now + 901, None).unwrap(),
            [slow, fast]
        );
        assert!(
            db.claim_background_feed(busy, next, now + 1, None)
                .unwrap()
                .is_none()
        );
        assert!(
            db.claim_background_feed(slow, next, now + 1, None)
                .unwrap()
                .is_some()
        );
        assert!(
            db.background_candidates(next, now + 1, None)
                .unwrap()
                .is_empty()
        );
    }
}
