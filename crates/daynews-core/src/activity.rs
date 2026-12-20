// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded device-local activity, independent of library availability and sync transactions.
use rusqlite::{Connection, params};
use std::sync::atomic::{AtomicU64, Ordering};
/// Reserve journal space for sync and startup failures even during bulk refreshes.
pub const FEED_LIMIT: usize = 750;
pub const LIBRARY_LIMIT: usize = 250;
pub const RETENTION_DAYS: i64 = 7;
const MAX_AGE: i64 = RETENTION_DAYS * 86_400;

static REVISION: AtomicU64 = AtomicU64::new(0);
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub time: i64,
    pub id: i64,
    pub operation: String,
    pub source: String,
    pub outcome: String,
    pub detail: String,
    pub metrics: Option<SyncMetrics>,
}

/// Bytes of successfully read or written object bodies; counts are sync transaction records.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncMetrics {
    pub elapsed_ms: i64,
    pub sent_bytes: i64,
    pub received_bytes: i64,
    pub uploaded: Option<i64>,
    pub downloaded: Option<i64>,
}

fn open() -> rusqlite::Result<Connection> {
    let dir = crate::store_dir();
    std::fs::create_dir_all(&dir).map_err(|_| rusqlite::Error::InvalidPath(dir.clone()))?;
    let db = Connection::open(dir.join("activity.sqlite"))?;
    db.busy_timeout(std::time::Duration::from_millis(500))?;
    initialize(&db)?;
    Ok(db)
}

fn initialize(db: &Connection) -> rusqlite::Result<()> {
    if db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? >= 1 {
        return Ok(());
    }
    // One migration for pre-metrics journals and the old global 1,000-row trigger.
    let tx = db.unchecked_transaction()?;
    tx.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS activity(
        id INTEGER PRIMARY KEY, time INTEGER NOT NULL, operation TEXT NOT NULL,
        source TEXT NOT NULL, outcome TEXT NOT NULL, detail TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS sync_metrics(
        activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
        elapsed_ms INTEGER NOT NULL, sent_bytes INTEGER NOT NULL, received_bytes INTEGER NOT NULL,
        uploaded INTEGER, downloaded INTEGER);
        CREATE INDEX IF NOT EXISTS activity_time ON activity(time);
        CREATE TRIGGER IF NOT EXISTS trim_sync_metrics AFTER DELETE ON activity
        BEGIN DELETE FROM sync_metrics WHERE activity_id=OLD.id; END;
        DROP TRIGGER IF EXISTS trim_activity;
        CREATE TRIGGER trim_activity AFTER INSERT ON activity
        BEGIN
          DELETE FROM activity WHERE time < NEW.time - {MAX_AGE};
        END;"
    ))?;
    for (name, test, limit) in [
        ("feed", "IN", FEED_LIMIT),
        ("library", "NOT IN", LIBRARY_LIMIT),
    ] {
        let group = format!("operation {test} ('fetch','background_fetch')");
        // Skip over just this category's bounded index. Expiration and manual
        // clearing leave gaps, so a rowid difference is not a count.
        let trim = format!(
            "DELETE FROM activity WHERE {group} AND id <=
            (SELECT id FROM activity WHERE {group} ORDER BY id DESC LIMIT 1 OFFSET {limit});"
        );
        tx.execute_batch(&format!(
            "CREATE INDEX IF NOT EXISTS activity_{name} ON activity(id) WHERE {group};
            CREATE TRIGGER IF NOT EXISTS trim_{name} AFTER INSERT ON activity WHEN NEW.{group}
            BEGIN {trim} END;
            {trim}"
        ))?;
    }
    tx.pragma_update(None, "user_version", 1)?;
    tx.commit()
}

/// Clear this device's activity and its associated metrics only. The sync scheduler
/// uses a separate diagnostic file for retry deadlines, including server backoff.
pub fn clear() -> rusqlite::Result<()> {
    let mut db = open()?;
    let tx = db.transaction()?;
    tx.execute("DELETE FROM activity", [])?;
    tx.execute("DELETE FROM sync_metrics", [])?;
    tx.commit()?;
    REVISION.fetch_add(1, Ordering::Release);
    Ok(())
}

/// Never include a raw driver message here. It may contain SQL, paths or article data.
pub(crate) fn database_detail(error: &day_persistence::DbError) -> String {
    let kind = format!("db.{:?}", error.kind);
    match error.message.as_str() {
        "news.webdav.read_only_recovery"
        | "sync.wrong_space"
        | "sync.identity"
        | "sync.busy"
        | "sync.invalid_wire"
        | "sync.integrity"
        | "sync.fork"
        | "sync.limit"
        | "sync.wrong_application_profile"
        | "sync.missing_space"
        | "sync.invalid_counter"
        | "sync.fork_quarantined"
        | "sync.lock_file"
        | "sync.epoch_frozen"
        | "sync.epoch_retired"
        | "sync.orphan_dirty_state"
        | "sync.retention_limit"
        | "sync.unsupported_schema"
        | "sync.invalid_or_oversized_transaction"
        | "credential.missing"
        | "credential.unavailable"
        | "credential.invalid"
        | "config.invalid"
        | "config.unavailable"
        | "library.uninitialized" => format!("{kind} · {}", error.message),
        _ => kind,
    }
}

/// Operation/outcome/detail codes are stable diagnostic identifiers. Only a feed title or
/// publisher hostname should be passed as source, never credentials or a full request URL.
pub fn record(operation: &str, source: &str, outcome: &str, detail: &str) {
    write(operation, source, outcome, detail, None);
}

pub fn record_sync(operation: &str, outcome: &str, detail: &str, metrics: &SyncMetrics) {
    write(operation, "", outcome, detail, Some(metrics));
}

fn write(
    operation: &str,
    source: &str,
    outcome: &str,
    detail: &str,
    metrics: Option<&SyncMetrics>,
) {
    let result = open().and_then(|mut db| {
        let tx = db.transaction()?;
        tx.execute(
            "INSERT INTO activity(time,operation,source,outcome,detail) VALUES(?,?,?,?,?)",
            params![daynews_time::now_unix(), operation, source, outcome, detail],
        )?;
        if let Some(m) = metrics {
            tx.execute(
                "INSERT INTO sync_metrics(activity_id,elapsed_ms,sent_bytes,received_bytes,uploaded,downloaded)
                 VALUES(?,?,?,?,?,?)",
                params![tx.last_insert_rowid(), m.elapsed_ms, m.sent_bytes, m.received_bytes, m.uploaded, m.downloaded],
            )?;
        }
        tx.commit()
    });
    match result {
        Ok(_) => {
            REVISION.fetch_add(1, Ordering::Release);
        }
        Err(error) => log::warn!("Activity journal: {error}"),
    }
}

pub fn recent(errors_only: bool) -> rusqlite::Result<Vec<Entry>> {
    let db = open()?;
    // Also expire an idle journal when the user first opens it after a long absence.
    db.execute(
        "DELETE FROM activity WHERE time < ?",
        [daynews_time::now_unix() - MAX_AGE],
    )?;
    let mut statement = db.prepare(
        "SELECT time,operation,source,outcome,detail,id,elapsed_ms,sent_bytes,received_bytes,uploaded,downloaded
        FROM activity LEFT JOIN sync_metrics ON activity_id=id
        WHERE NOT ? OR outcome IN ('error','expired','warning') ORDER BY id DESC",
    )?;
    statement
        .query_map([errors_only], |row| {
            Ok(Entry {
                time: row.get(0)?,
                id: row.get(5)?,
                operation: row.get(1)?,
                source: row.get(2)?,
                outcome: row.get(3)?,
                detail: row.get(4)?,
                metrics: match row.get::<_, Option<i64>>(6)? {
                    Some(elapsed_ms) => Some(SyncMetrics {
                        elapsed_ms,
                        sent_bytes: row.get(7)?,
                        received_bytes: row.get(8)?,
                        uploaded: row.get(9)?,
                        downloaded: row.get(10)?,
                    }),
                    None => None,
                },
            })
        })?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_refresh_does_not_evict_library_failures_and_expiration_removes_metrics() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE activity(id INTEGER PRIMARY KEY, time INTEGER NOT NULL,
            operation TEXT NOT NULL, source TEXT NOT NULL, outcome TEXT NOT NULL, detail TEXT NOT NULL);
            CREATE TRIGGER trim_activity AFTER INSERT ON activity
            BEGIN DELETE FROM activity WHERE id <= NEW.id-1000; END;").unwrap();
        initialize(&db).unwrap();
        initialize(&db).unwrap();
        for (operation, limit) in [("sync", LIBRARY_LIMIT), ("fetch", FEED_LIMIT)] {
            for i in 0..limit + 40 {
                db.execute("INSERT INTO activity(time,operation,source,outcome,detail) VALUES(1,?,'','error',?)",
                    params![operation, i.to_string()]).unwrap();
            }
            let oldest: String = db
                .query_row(
                    "SELECT detail FROM activity WHERE operation=? ORDER BY id LIMIT 1",
                    [operation],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(oldest, "40");
        }
        let count = || {
            db.query_row("SELECT count(*) FROM activity", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!(count(), i64::try_from(FEED_LIMIT + LIBRARY_LIMIT).unwrap());
        db.execute_batch("INSERT INTO sync_metrics SELECT id,0,0,0,NULL,NULL FROM activity WHERE operation='sync';").unwrap();
        db.execute("INSERT INTO activity(time,operation,source,outcome,detail) VALUES(?,'background_fetch','','updated','')", [MAX_AGE+2]).unwrap();
        assert_eq!(count(), 1);
        assert_eq!(
            db.query_row("SELECT count(*) FROM sync_metrics", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn only_known_database_reasons_leave_the_worker() {
        assert_eq!(
            database_detail(&day_persistence::DbError::driver("private SQL and URL")),
            "db.Driver"
        );
        assert!(
            database_detail(&day_persistence::DbError::driver("sync.wrong_space"))
                .contains("sync.wrong_space")
        );
    }
}
