// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded device-local activity, independent of library availability and sync transactions.
use rusqlite::{Connection, params};
use std::sync::atomic::{AtomicU64, Ordering};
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
}

fn open() -> rusqlite::Result<Connection> {
    let dir = crate::store_dir();
    std::fs::create_dir_all(&dir).map_err(|_| rusqlite::Error::InvalidPath(dir.clone()))?;
    let db = Connection::open(dir.join("activity.sqlite"))?;
    db.busy_timeout(std::time::Duration::from_millis(500))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS activity(
        id INTEGER PRIMARY KEY, time INTEGER NOT NULL, operation TEXT NOT NULL,
        source TEXT NOT NULL, outcome TEXT NOT NULL, detail TEXT NOT NULL);
        CREATE TRIGGER IF NOT EXISTS trim_activity AFTER INSERT ON activity
        BEGIN DELETE FROM activity WHERE id <= NEW.id-1000; END;",
    )?;
    Ok(db)
}

/// Operation/outcome/detail codes are stable diagnostic identifiers. Only a feed title or
/// publisher hostname should be passed as source, never credentials or a full request URL.
pub fn record(operation: &str, source: &str, outcome: &str, detail: &str) {
    let result = open().and_then(|db| {
        db.execute(
            "INSERT INTO activity(time,operation,source,outcome,detail) VALUES(?,?,?,?,?)",
            params![daynews_time::now_unix(), operation, source, outcome, detail],
        )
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
    let mut statement = db.prepare(
        "SELECT time,operation,source,outcome,detail,id FROM activity
        WHERE NOT ? OR outcome IN ('error','expired') ORDER BY id DESC LIMIT 1000",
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
            })
        })?
        .collect()
}
