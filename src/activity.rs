// SPDX-License-Identifier: GPL-2.0-or-later
//! The device's activity journal, shared by foreground refresh and scheduled work.
use crate::{res, theme};
use day::prelude::*;
use daynews_core::activity::{self, Entry};

pub fn page() -> impl Piece {
    let errors_only = Signal::new(false);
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

    let visible = Memo::new(move || {
        let filter = errors_only.get();
        entries.with(|rows| {
            rows.iter()
                .filter(|e| !filter || matches!(e.outcome.as_str(), "error" | "expired"))
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    // Settings provides one scrolling container on the phone and a content-sized panel
    // on Mac. Render a bounded page into it so a nested list never collapses to zero.
    const PAGE_SIZE: usize = 25;
    let page = Signal::new(0usize);
    day::reactive::watch(move || errors_only.get(), move |_, _| page.set(0));
    let last_page = move || visible.with(|rows| rows.len().saturating_sub(1) / PAGE_SIZE);
    let current_page = move || page.get().min(last_page());
    column((
        row((
            labeled(
                res::str::activity_errors(),
                toggle(errors_only).id(day::id!(activity_errors)),
            ),
            spacer(),
            button(res::str::activity_copy())
                .id(day::id!(activity_copy))
                .enabled(move || visible.with(|rows| !rows.is_empty()))
                .action(move || {
                    let text = visible.with(|rows| {
                        rows.iter()
                            .map(|e| {
                                [headline(e), context(e), e.detail.clone()]
                                    .into_iter()
                                    .filter(|line| !line.is_empty())
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .collect::<Vec<_>>()
                            .join("\n\n")
                    });
                    let _ = day::clipboard::set_text(&text);
                }),
        ))
        .spacing(Space::M),
        when(
            move || failed.get(),
            || label(res::str::activity_load_failed()),
        ),
        when(
            move || loaded.get() && !failed.get() && visible.with(Vec::is_empty),
            move || {
                label(move || {
                    if errors_only.get() {
                        res::str::activity_no_errors().format()
                    } else {
                        res::str::activity_empty().format()
                    }
                })
            },
        ),
        each(
            items(
                move || {
                    let start = current_page() * PAGE_SIZE;
                    visible.with(|rows| rows.iter().skip(start).take(PAGE_SIZE).cloned().collect())
                },
                |e: &Entry| e.id,
            ),
            |slot: ItemSlot<Entry, i64>| {
                column((
                    label(move || slot.field(headline)),
                    label(move || slot.field(context))
                        .font(Font::Caption)
                        .color(theme::TEXT_MUTED),
                    when(
                        move || slot.field(|e| !e.detail.is_empty()),
                        move || label(move || slot.field(|e| e.detail.clone())).font(Font::Caption),
                    ),
                ))
                .align(HAlign::Leading)
                .grow(Dimension::Width)
            },
        ),
        when(
            move || last_page() > 0,
            move || {
                row((
                    button(res::str::activity_newer())
                        .id(day::id!(activity_newer))
                        .enabled(move || current_page() > 0)
                        .action(move || page.set(current_page().saturating_sub(1))),
                    spacer(),
                    button(res::str::activity_older())
                        .id(day::id!(activity_older))
                        .enabled(move || current_page() < last_page())
                        .action(move || page.set((current_page() + 1).min(last_page()))),
                ))
                .grow(Dimension::Width)
            },
        ),
    ))
    .spacing(Space::S)
    .padding(Space::M)
    // AppKit fits its preferences window before the first journal read finishes.
    .min_height(if cfg!(feature = "appkit") { 320.0 } else { 0.0 })
    .grow(Dimension::Width)
    .id(day::id!(activity_list))
}

fn headline(entry: &Entry) -> String {
    let operation = match entry.operation.as_str() {
        "background" => res::str::activity_background(),
        "background_sync" => res::str::activity_background_sync(),
        "exit_sync" => res::str::activity_exit_sync(),
        "sync" => res::str::activity_sync(),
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
