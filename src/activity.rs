// SPDX-License-Identifier: GPL-2.0-or-later
//! The device's activity journal, shared by foreground refresh and scheduled work.
use crate::res;
// Builds without WebDAV still expose the local refresh journal.
#[cfg(not(feature = "experimental-webdav"))]
mod viewer;
use day::prelude::*;
#[cfg(feature = "experimental-webdav")]
use day_piece_webdav_settings::activity as viewer;
use daynews_core::activity::{self, Entry};

pub fn button_row() -> day_piece_settings::Row {
    viewer::button_row(res::str::activity_log(), page)
}

/// Use the same window identity and content as the Sync settings action so
/// clicking another failure brings the existing viewer forward.
pub fn open_log() {
    const WINDOW: &str = "webdav.activity";
    day::open_window(
        day::WindowOptions::default()
            .key(WINDOW)
            .title(res::str::activity_log().format())
            .size(660.0, 520.0)
            .min_size(360.0, 280.0)
            .remember_frame(WINDOW),
        || page(None),
    );
}

fn page(sheet: Option<Signal<bool>>) -> impl Piece {
    let entries = Signal::new(Vec::<Entry>::new());
    let failed = Signal::new(false);
    let loaded = Signal::new(false);
    // A cold launch reads the persistent journal. While open, query again only after a
    // writer commits or if the previous read failed, including after a locked-device error.
    let refresh = day::task(async move {
        let mut last_read = None;
        loop {
            let revision = activity::revision();
            if last_read != Some(revision) {
                match day_async::spawn_blocking(|| activity::recent(false)).await {
                    Ok(Ok(rows)) => {
                        entries.set_if_changed(rows);
                        failed.set_if_changed(false);
                        last_read = Some(revision);
                    }
                    _ => failed.set_if_changed(true),
                }
                loaded.set_if_changed(true);
            }
            day::sleep(1000).await;
        }
    });
    day::reactive::Scope::current().on_cleanup(move || refresh.abort());

    viewer::log_with_actions(
        move || {
            entries.with(|rows| {
                rows.iter()
                    .map(|e| viewer::Entry {
                        id: e.id,
                        level: match e.outcome.as_str() {
                            "error" => viewer::Level::Error,
                            "expired" | "warning" => viewer::Level::Warning,
                            "completed" | "updated" => viewer::Level::Success,
                            _ => viewer::Level::Info,
                        },
                        headline: headline(e),
                        context: context(e),
                        detail: detail(e),
                    })
                    .collect()
            })
        },
        loaded,
        failed,
        viewer::Labels {
            title: res::str::activity_log(),
            done: res::str::activity_done(),
            details: res::str::activity_entry_details(),
            errors: res::str::activity_errors(),
            copy: res::str::activity_copy(),
            load_failed: res::str::activity_load_failed(),
            no_errors: res::str::activity_no_errors(),
            empty: res::str::activity_empty(),
        },
        sheet,
        actions(entries),
    )
}

fn actions(entries: Signal<Vec<Entry>>) -> impl Piece {
    let clearing = Signal::new(false);
    let clear_failed = Signal::new(false);
    column((
        divider(),
        row((
            label(res::str::activity_retention(res::str::ActivityRetention {
                days: activity::RETENTION_DAYS as f64,
                feeds: activity::FEED_LIMIT as f64,
                other: activity::LIBRARY_LIMIT as f64,
            }))
            .font(Font::Caption)
            .secondary()
            .grow(Dimension::Width),
            button(res::str::activity_clear())
                .id(day::id!(activity_clear))
                .enabled(move || !clearing.get() && entries.with(|rows| !rows.is_empty()))
                .action(move || {
                    let dialog = alert(res::str::activity_clear_title())
                        .message(res::str::activity_clear_message())
                        .destructive(res::str::activity_clear(), ())
                        .cancel(res::str::sync_cancel());
                    day::task(async move {
                        if dialog.present().await.is_some() {
                            clearing.set(true);
                            let cleared = matches!(
                                day_async::spawn_blocking(activity::clear).await,
                                Ok(Ok(()))
                            );
                            // The revision-driven refresh also picks up any concurrent writes.
                            clear_failed.set_if_changed(!cleared);
                            clearing.set(false);
                        }
                    });
                }),
        ))
        .spacing(Space::S)
        .align(VAlign::Center)
        .padding(Space::M),
        when(
            move || clear_failed.get(),
            || label(res::str::activity_clear_failed()),
        ),
    ))
    .grow(Dimension::Width)
}

fn detail(entry: &Entry) -> String {
    let mut lines = Vec::new();
    if let Some(m) = &entry.metrics {
        lines.push(
            res::str::activity_sync_transfer(res::str::ActivitySyncTransfer {
                elapsed: m.elapsed_ms as f64,
                sent: m.sent_bytes as f64,
                received: m.received_bytes as f64,
            })
            .format(),
        );
        if let (Some(uploaded), Some(downloaded)) = (m.uploaded, m.downloaded) {
            lines.push(
                res::str::activity_sync_records(res::str::ActivitySyncRecords {
                    uploaded: uploaded as f64,
                    downloaded: downloaded as f64,
                })
                .format(),
            );
        }
    }
    if !entry.detail.is_empty() {
        #[cfg(feature = "experimental-webdav")]
        lines.push(crate::library_sync::activity_detail(
            &entry.outcome,
            &entry.detail,
        ));
        #[cfg(not(feature = "experimental-webdav"))]
        lines.push(entry.detail.clone());
    }
    lines.join("\n")
}

fn headline(entry: &Entry) -> String {
    let operation = match entry.operation.as_str() {
        "background" => res::str::activity_background(),
        "background_sync" => res::str::activity_background_sync(),
        "exit_sync" => res::str::activity_exit_sync(),
        "sync" => res::str::activity_sync(),
        "library_open" => res::str::activity_library_open(),
        "background_fetch" => res::str::activity_background_fetch(),
        "schedule" => res::str::activity_schedule(),
        "fetch" => res::str::activity_foreground_fetch(),
        _ => res::str::activity_other(),
    }
    .format();
    let outcome = match entry.outcome.as_str() {
        "started" => res::str::activity_started(),
        "completed" => res::str::activity_completed(),
        "updated" => res::str::activity_updated(),
        "unchanged" => res::str::activity_unchanged(),
        "expired" => res::str::activity_expired(),
        "warning" => res::str::activity_warning(),
        "error" => res::str::activity_error(),
        _ => res::str::activity_other(),
    }
    .format();
    res::str::activity_pair(res::str::ActivityPair {
        first: operation,
        second: outcome,
    })
    .format()
}

fn context(entry: &Entry) -> String {
    let time = res::str::activity_time(crate::format::local_time(entry.time) as f64).format();
    if entry.source.is_empty() {
        time
    } else {
        res::str::activity_pair(res::str::ActivityPair {
            first: time,
            second: entry.source.as_str(),
        })
        .format()
    }
}
