// SPDX-License-Identifier: GPL-2.0-or-later
#![cfg(all(feature = "experimental-webdav", not(target_arch = "wasm32")))]

use daynews_core::{BackgroundResult, LIBRARY, activity, background_refresh};
use daynews_db::Db;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

#[test]
fn cold_refresh_imports_logs_and_updates_the_badge() {
    // Use a subprocess to isolate the standard platform storage and preferences overrides.
    const TEST_DIR: &str = "FLEET_COLD_TEST_DIR";
    let Some(dir) = std::env::var_os(TEST_DIR) else {
        let dir = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "cold_refresh_imports_logs_and_updates_the_badge"])
            .env(TEST_DIR, dir.path())
            .env("DAY_DATA_DIR", dir.path())
            .env("DAY_PREFS_DIR", dir.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    };
    let path = std::path::PathBuf::from(dir).join(LIBRARY);
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}/rss", server.local_addr().unwrap());
    let db = Db::open(&path).unwrap();
    let id = db.add_feed(&url, "Synthetic publisher", None);
    db.container.save().unwrap();
    drop(db);

    let response = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut input = BufReader::new(&stream);
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        assert!(line.starts_with("GET /rss "));
        loop {
            line.clear();
            if input.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        let body = r#"<rss version="2.0"><channel><title>Synthetic publisher</title>
            <link>https://example.invalid</link><description>Fixture</description>
            <item><guid isPermaLink="false">a</guid><title>A</title></item>
            <item><guid isPermaLink="false">b</guid><title>B</title></item></channel></rss>"#;
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    let badge = std::cell::Cell::new(0);
    assert_eq!(
        background_refresh(None, || false, |n| badge.set(n)),
        BackgroundResult::Completed
    );
    assert_eq!(badge.get(), 2, "{:?}", activity::recent(false));
    response.join().unwrap();
    let db = Db::open(&path).unwrap();
    assert_eq!(db.subscribed_unread().unwrap(), [(id, 2)]);
    drop(db);
    let log = activity::recent(false).unwrap();
    assert!(
        log.iter()
            .any(|e| e.operation == "background_fetch" && e.outcome == "updated")
    );
    assert!(activity::recent(true).unwrap().is_empty());
    assert_eq!(
        background_refresh(None, || false, |n| badge.set(n)),
        BackgroundResult::Completed
    );
    assert_eq!(
        activity::recent(false)
            .unwrap()
            .iter()
            .filter(|e| e.operation == "background_fetch" && e.outcome == "started")
            .count(),
        1
    );
}

#[test]
fn existing_activity_gains_metrics_and_preserves_unknown_counts() {
    // A previous release's synthetic journal is upgraded in a device-local subprocess.
    const CHILD: &str = "FLEET_ACTIVITY_METRICS_FIXTURE";
    let Some(dir) = std::env::var_os(CHILD) else {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "existing_activity_gains_metrics_and_preserves_unknown_counts",
            ])
            .env(CHILD, dir.path())
            .env("DAY_DATA_DIR", dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let file = std::path::PathBuf::from(dir).join("activity.sqlite");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("CREATE TABLE activity(id INTEGER PRIMARY KEY, time INTEGER NOT NULL, operation TEXT NOT NULL,
        source TEXT NOT NULL, outcome TEXT NOT NULL, detail TEXT NOT NULL);
        INSERT INTO activity VALUES(1,unixepoch(),'sync','','completed','');").unwrap();
    let transfer = activity::SyncMetrics {
        elapsed_ms: 120,
        sent_bytes: 81,
        received_bytes: 34,
        uploaded: Some(2),
        downloaded: Some(0),
    };
    activity::record_sync("sync", "completed", "", &transfer);
    let partial = activity::SyncMetrics {
        elapsed_ms: 70,
        received_bytes: 8,
        ..Default::default()
    };
    activity::record_sync("sync", "error", "sync.store", &partial);
    let log = activity::recent(false).unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log[0].metrics.as_ref(), Some(&partial));
    assert_eq!(log[1].metrics.as_ref(), Some(&transfer));
    assert_eq!(log[2].metrics, None);
    assert_eq!(activity::recent(true).unwrap(), [log[0].clone()]);
    let before = activity::revision();
    activity::clear().unwrap();
    assert!(activity::revision() > before);
    assert!(activity::recent(false).unwrap().is_empty());
    let remaining: i64 = db
        .query_row("SELECT count(*) FROM sync_metrics", [], |r| r.get(0))
        .unwrap();
    assert_eq!(remaining, 0);
}
