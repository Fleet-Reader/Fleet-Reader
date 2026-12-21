// SPDX-License-Identifier: GPL-2.0-or-later
//! Native feed overviews with a refresh schedule, article metrics and a word cloud.
use crate::res;
use crate::theme;
use day::prelude::*;
use day_core::{Boundary, Flex, Layout, LayoutOps};
use day_spec::{Affine, Point, Proposal, Rect};
use daynews_db::{
    Scope,
    dashboard::{Dashboard, PollingFeed},
};
use std::rc::Rc;

type Data = Signal<Option<Dashboard>>;
/// A card's title line; its color follows the live palette, so it stays a closure.
const HEADLINE: TextPreset = TextPreset::new(Font::Headline).single_line();
/// A card's one-line caption; the muted color follows the live palette.
const CAPTION: TextPreset = TextPreset::new(Font::Caption).single_line();
fn read<T: Default>(data: Data, f: impl FnOnce(&Dashboard) -> T) -> T {
    data.with(|snapshot| snapshot.as_ref().map(f).unwrap_or_default())
}
fn feed_page_url(data: Data) -> Option<String> {
    read(data, |d| {
        d.site_url
            .clone()
            .filter(|url| !url.trim().is_empty())
            .or_else(|| d.feed_url.clone().filter(|url| !url.trim().is_empty()))
    })
}
fn title(scope: Scope, data: Data) -> String {
    match scope {
        Scope::Feed(_) => read(data, |d| d.title.clone()),
        Scope::Today => res::str::nav_today().format(),
        Scope::Unread => res::str::nav_all_unread().format(),
        Scope::Starred => res::str::nav_starred().format(),
        Scope::All => res::str::nav_all_articles().format(),
        Scope::Folder(id) => daynews_core::state().folders.with(|f| {
            f.iter()
                .find(|f| f.id == id)
                .map(|f| f.name.clone())
                .unwrap_or_default()
        }),
        Scope::Tag(id) => daynews_core::state().tags.with(|f| {
            f.iter()
                .find(|f| f.id == id)
                .map(|f| f.name.clone())
                .unwrap_or_default()
        }),
    }
}
fn accent(scope: Scope) -> Ink {
    match scope {
        Scope::Starred => theme::STAR,
        Scope::Today => Ink::adaptive(Color::hex(0x168A76), Color::hex(0x65D7BF)),
        Scope::Unread => Ink::adaptive(Color::hex(0x7751C8), Color::hex(0xB49BFF)),
        _ => theme::ACCENT,
    }
}
fn card<P: Piece>(content: P) -> impl Piece {
    // The fill and the hairline are one native surface under the card's controls: a canvas
    // overlay would cover their hit testing even when it paints only a thin border.
    content.padding(Space::M).padding(1.0).surface(
        Surface::new()
            .fill(theme::BG_ALT)
            .corner_radius(14.0)
            .border(theme::RULE.with_alpha(0.65), 1.0),
    )
}

fn metric(
    label_text: impl Fn() -> String + 'static,
    amount: impl Fn() -> String + 'static,
    scope: Signal<Scope>,
) -> AnyPiece {
    column((
        label(amount)
            .font(Font::Title2)
            .weight(FontWeight::Bold)
            .color(move || accent(scope.get()))
            .single_line(),
        label(label_text).preset(&CAPTION).color(theme::TEXT_MUTED),
    ))
    .spacing(3.0)
    .align(HAlign::Leading)
    .grow(Dimension::Width)
    .any()
}
fn cadence(seconds: i64) -> String {
    if seconds >= 86400 {
        res::str::dashboard_daily().format()
    } else if seconds < 3600 {
        res::str::dashboard_every_minutes((seconds / 60) as f64).format()
    } else {
        res::str::dashboard_every_hours(seconds as f64 / 3600.0).format()
    }
}
fn next_check(data: Data) -> Option<i64> {
    let (mode, fixed) = crate::refresh_schedule::schedule();
    if mode == 0 {
        return None;
    }
    read(data, |d| {
        d.feeds
            .iter()
            .filter_map(|feed| {
                let deadline = if crate::refresh_schedule::automatic(mode) {
                    feed.next.or(feed
                        .last_checked
                        .map(|last| last.saturating_add(feed.interval)))
                } else {
                    fixed
                };
                deadline.map(|deadline| deadline.max(feed.retry_after.unwrap_or(0)))
            })
            .min()
    })
}
/// The refresh schedule: the cadence, then the next check and its countdown.
fn schedule(data: Data, clock: Signal<i64>) -> AnyPiece {
    column((
        row((
            label(res::str::dashboard_automatic())
                .font(Font::Caption2)
                .weight(FontWeight::Bold)
                .color(theme::ACCENT),
            spacer(),
            label(move || {
                let intervals = read(data, |d| {
                    d.feeds.iter().map(|f| f.interval).collect::<Vec<_>>()
                });
                match (intervals.iter().min(), intervals.iter().max()) {
                    (Some(a), Some(b)) if a != b => {
                        res::str::dashboard_interval_range(res::str::DashboardIntervalRange {
                            fast: cadence(*a),
                            slow: cadence(*b),
                        })
                        .format()
                    }
                    (Some(a), _) => cadence(*a),
                    _ => res::str::dashboard_no_schedule().format(),
                }
            })
            .font(Font::Footnote)
            .weight(FontWeight::Semibold)
            .color(theme::TEXT)
            .single_line(),
        ))
        .align(VAlign::Center)
        .grow(Dimension::Width),
        row((
            label(move || match next_check(data) {
                Some(next) => {
                    let local =
                        next + i64::from(daynews_time::local_offset_seconds(next).unwrap_or(0));
                    res::str::dashboard_next(local as f64).format()
                }
                None if crate::refresh_schedule::schedule().0 == 0 => {
                    res::str::dashboard_manual().format()
                }
                _ => res::str::dashboard_no_schedule().format(),
            })
            .preset(&CAPTION)
            .color(theme::TEXT_MUTED)
            .grow(Dimension::Width),
            label(move || {
                let now = clock.get();
                if daynews_core::state().updating_feeds.with(|active| {
                    read(data, |d| {
                        d.feeds.iter().any(|feed| active.contains_key(&feed.id))
                    })
                }) {
                    return res::str::dashboard_refreshing().format();
                }
                let Some(next) = next_check(data) else {
                    return String::new();
                };
                let remaining = next.saturating_sub(now).max(0);
                if remaining == 0 {
                    return res::str::dashboard_due().format();
                }
                res::str::dashboard_countdown(res::str::DashboardCountdown {
                    hours: (remaining / 3600) as f64,
                    minutes: ((remaining / 60) % 60) as f64,
                    seconds: (remaining % 60) as f64,
                })
                .format()
            })
            .font(Font::Footnote)
            .weight(FontWeight::Semibold)
            .color(theme::ACCENT)
            .tabular()
            .id(day::id!(dashboard_refresh_countdown)),
        ))
        .spacing(Space::S)
        .align(VAlign::Center)
        .grow(Dimension::Width),
    ))
    .spacing(5.0)
    .align(HAlign::Leading)
    .grow(Dimension::Width)
    .any()
}
/// Why the schedule is what it is: backing off, a fixed interval, or the automatic policy.
fn policy(data: Data) -> String {
    if read(data, |d| {
        d.feeds
            .iter()
            .any(|f| f.last_error.is_some() || f.retry_after.is_some())
    }) {
        res::str::dashboard_backoff().format()
    } else if !crate::refresh_schedule::automatic(crate::refresh_schedule::schedule().0)
        && crate::refresh_schedule::schedule().0 != 0
    {
        res::str::dashboard_fixed().format()
    } else {
        res::str::dashboard_policy().format()
    }
}
// Older databases stored arbitrary platform messages. Never display those verbatim:
// a network error can include a subscription token or part of the server response.
fn failure_text(feed: &PollingFeed) -> String {
    let error = feed.last_error.as_deref().unwrap_or_default();
    let status = error
        .strip_prefix("HTTP ")
        .or_else(|| error.strip_prefix("server returned HTTP "))
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|s| (100..600).contains(s));
    let reason = match error {
        "http.dns" | "network error: Dns" => res::str::feed_failure_dns(),
        "http.timeout" | "network error: Timeout" => res::str::feed_failure_timeout(),
        "http.connect" | "network error: Connect" => res::str::feed_failure_connect(),
        "http.tls" => res::str::feed_failure_tls(),
        "http.network_restricted" => res::str::feed_failure_restricted(),
        "http.body_too_large" => res::str::feed_failure_large(),
        "http.redirect_limit" => res::str::feed_failure_redirect(),
        _ if error.contains("App Transport Security") => res::str::feed_failure_insecure(),
        _ if error == "feed.parse" || error.starts_with("could not parse feed:") => {
            res::str::feed_failure_parse()
        }
        _ => status.map_or_else(res::str::feed_failure_other, |n| {
            res::str::feed_failure_http(n.to_string())
        }),
    };
    res::str::feed_failure_detail(res::str::FeedFailureDetail {
        count: f64::from(feed.failures.max(1)),
        reason: reason.format(),
    })
    .format()
}

fn failures(data: Data, clock: Signal<i64>) -> impl Piece {
    let count = move || {
        read(data, |d| {
            d.feeds.iter().filter(|f| f.last_error.is_some()).count()
        })
    };
    when(
        move || count() > 0,
        move || {
            disclosure_group(
                move || res::str::feed_failures(count() as f64),
                move || {
                    column((each(
                        items(
                            move || {
                                read(data, |d| {
                                    let mut feeds: Vec<_> = d
                                        .feeds
                                        .iter()
                                        .filter(|f| f.last_error.is_some())
                                        .cloned()
                                        .collect();
                                    feeds.sort_by_key(|f| std::cmp::Reverse(f.failures));
                                    feeds
                                })
                            },
                            |feed: &PollingFeed| feed.id,
                        ),
                        move |slot| {
                            let id = slot.get().id;
                            row((
                                column((
                                    label(move || slot.get().title)
                                        .font(Font::Headline)
                                        .single_line(),
                                    label(move || failure_text(&slot.get()))
                                        .font(Font::Footnote)
                                        .color(theme::TEXT_MUTED)
                                        .grow(Dimension::Width),
                                ))
                                .align(HAlign::Leading)
                                .grow(Dimension::Width),
                                button(res::str::feed_failure_retry())
                                    .enabled(move || {
                                        daynews_core::state().refresh_progress.get().is_none()
                                            && slot
                                                .get()
                                                .retry_after
                                                .is_none_or(|until| until <= clock.get())
                                    })
                                    .action(move || daynews_core::refresh_feed(id))
                                    .id(day::id!(feed_failure_retry, id)),
                            ))
                            .align(VAlign::Center)
                            .spacing(Space::S)
                            .grow(Dimension::Width)
                        },
                    ),))
                    .spacing(Space::S)
                    .grow(Dimension::Width)
                },
            )
            .id(day::id!(dashboard_failures))
            .grow(Dimension::Width)
        },
    )
}

/// The refresh schedule and its policy for a group of feeds.
fn forecast(data: Data, clock: Signal<i64>) -> AnyPiece {
    card(
        column((
            schedule(data, clock),
            failures(data, clock),
            label(move || policy(data))
                .font(Font::Caption2)
                .color(theme::TEXT_MUTED)
                .single_line()
                .grow(Dimension::Width),
        ))
        .spacing(5.0)
        .align(HAlign::Leading)
        .grow(Dimension::Width),
    )
    .any()
}

pub fn dashboard() -> impl Piece {
    let scope = daynews_core::scene().scope;
    let data: Data = Signal::new(None);
    let now = daynews_time::now_unix();
    let local_day = Signal::new(daynews_time::start_of_day(now));
    daynews_core::watch_dashboard(scope, local_day, data);
    let clock = Signal::new(now);
    let timer = day::task(async move {
        loop {
            day::sleep(1000).await;
            let now = daynews_time::now_unix();
            clock.set(now);
            local_day.set_if_changed(daynews_time::start_of_day(now));
        }
    });
    day::reactive::Scope::current().on_cleanup(move || timer.abort());
    let hero_text = column((
        label(move || title(scope.get(), data))
            .font(Font::Title)
            .weight(FontWeight::Bold)
            .color(theme::TEXT)
            .single_line()
            .a11y(|a| a.role(Role::Heading(1)))
            .id(day::id!(dashboard_title)),
        when(
            move || {
                matches!(scope.get(), Scope::Feed(_))
                    && read(data, |d| {
                        d.description
                            .as_deref()
                            .is_some_and(|s| !s.trim().is_empty())
                    })
            },
            move || {
                label(move || read(data, |d| d.description.clone()).unwrap_or_default())
                    .font(Font::Footnote)
                    .single_line()
                    .color(theme::TEXT_MUTED)
            },
        ),
        when(
            move || matches!(scope.get(), Scope::Feed(_)) && feed_page_url(data).is_some(),
            move || {
                label(move || feed_page_url(data).unwrap_or_default())
                    .font(Font::Caption2)
                    .single_line()
                    .color(move || accent(scope.get()))
                    .on_tap(move || {
                        if let Some(url) = feed_page_url(data) {
                            let feed = match scope.get_untracked() {
                                Scope::Feed(feed) => Some(feed),
                                _ => None,
                            };
                            crate::site_browser::open_link(&url, feed);
                        }
                    })
                    .a11y(|b| b.role(Role::Button))
                    .id(day::id!(dashboard_feed_link))
            },
        )
        .otherwise(move || {
            label(move || {
                if data.get().is_none() {
                    return res::str::dashboard_loading().format();
                }
                if read(data, |d| d.total) == 0 {
                    return res::str::dashboard_empty().format();
                }
                res::str::dashboard_authors(read(data, |d| d.authors) as f64).format()
            })
            .font(Font::Caption2)
            .single_line()
            .color(move || accent(scope.get()))
            .id(day::id!(dashboard_summary))
        }),
    ))
    .spacing(5.0)
    .align(HAlign::Leading)
    .grow(Dimension::Width)
    .any();
    let hero = row((
        keyed(
            move || {
                let downloaded = match scope.get() {
                    Scope::Feed(id) => {
                        crate::feed_icons::paths().with(|paths| paths.get(&id).cloned())
                    }
                    _ => None,
                };
                Some((scope.get(), downloaded))
            },
            |(scope, path)| {
                let scope = *scope;
                if let Some(path) = path {
                    image(path.clone()).decorative().frame(42.0, 42.0).any()
                } else {
                    vector(match scope {
                        Scope::Today => res::vectors::dashboard_today,
                        Scope::Unread => res::vectors::dashboard_unread,
                        Scope::Starred => res::vectors::dashboard_starred,
                        Scope::Feed(_) => res::vectors::dashboard_feed,
                        _ => res::vectors::dashboard_all,
                    })
                    .tint(move || accent(scope))
                    .decorative()
                    .frame(42.0, 42.0)
                    .any()
                }
            },
        )
        .padding(Space::M)
        .background(move || accent(scope.get()).with_alpha(0.1))
        .corner_radius(18.0),
        hero_text,
    ))
    .spacing(14.0)
    .align(VAlign::Center)
    .grow(Dimension::Width)
    .any();
    let metrics = row((
        metric(
            || res::str::dashboard_articles().format(),
            move || res::str::dashboard_number(read(data, |d| d.total) as f64).format(),
            scope,
        ),
        metric(
            || res::str::dashboard_unread().format(),
            move || res::str::dashboard_number(read(data, |d| d.unread) as f64).format(),
            scope,
        ),
        metric(
            || res::str::dashboard_reading().format(),
            move || {
                res::str::dashboard_minutes(read(data, |d| d.words.div_ceil(240)) as f64).format()
            },
            scope,
        ),
        metric(
            move || {
                if matches!(scope.get(), Scope::Feed(_)) {
                    res::str::dashboard_contributors().format()
                } else {
                    res::str::dashboard_publishers().format()
                }
            },
            move || {
                res::str::dashboard_number(read(data, |d| {
                    if matches!(scope.get(), Scope::Feed(_)) {
                        d.authors
                    } else {
                        d.publishers.len()
                    }
                }) as f64)
                .format()
            },
            scope,
        ),
    ))
    .spacing(10.0)
    .align(VAlign::Center)
    .grow(Dimension::Width)
    .any();
    let words = Signal::new(None);
    daynews_core::watch_word_cloud(data, words);
    let details = switch(
        move || match scope.get() {
            Scope::Feed(id) => Some((id, daynews_core::state().folders.with(Vec::len))),
            _ => None,
        },
        move |key| match *key {
            Some((feed, _)) => feed_settings(feed, data, scope, clock),
            None => forecast(data, clock),
        },
    );
    scroll(
        DashboardPieces([
            hero,
            details.any(),
            metrics,
            when(
                move || read(data, |d| d.total > 0),
                move || words_card(words, scope, local_day),
            )
            .any(),
        ])
        .padding(18.0),
    )
    .background(theme::BG)
    .id(day::id!(feed_dashboard))
    .grow(Dimension::Both)
}

/// A feed's settings, in one aligned form under its name: two columns of labeled controls where
/// the window is wide enough, one on a phone. Its refresh schedule and its actions (Refresh Now,
/// Unsubscribe) close the same card.
fn feed_settings(feed: u64, data: Data, scope: Signal<Scope>, clock: Signal<i64>) -> AnyPiece {
    let name = || {
        labeled(
            res::str::feed_name_label(),
            button(res::str::rename_feed())
                .action(move || crate::feed_list::rename_feed(feed))
                .id(day::id!(dashboard_rename_feed)),
        )
    };
    let collection = || {
        labeled(
            res::str::collection_menu(),
            crate::feed_list::collection_picker(feed),
        )
    };
    let inline = || {
        labeled(
            res::str::reader_inline_mode(),
            crate::reader_options::inline_toggle(feed),
        )
    };
    let auto = || {
        labeled(
            res::str::reader_auto_mode(),
            crate::reader_options::auto_toggle(feed),
        )
    };
    let badge = || {
        labeled(
            res::str::badge_include_feed(),
            toggle(crate::badges::IncludeFeed(feed)).id(day::id!(feed_include_badge)),
        )
    };
    let script = || {
        labeled(
            res::str::reader_script_label(),
            crate::reader_scripts::feed_controls(feed),
        )
    };
    let site = || {
        labeled(
            res::str::site_label(),
            crate::site_browser::site_controls(feed),
        )
    };
    let compact = day::size_class().is_none_or(|size| size.width == WidthClass::Compact);
    let rows = if compact {
        column((
            name(),
            collection(),
            badge(),
            inline(),
            auto(),
            script(),
            site(),
        ))
        .spacing(4.0)
        .any()
    } else {
        grid((
            // The buttons and the picker down the first column, the switches beside them.
            grid_row((name(), inline())),
            grid_row((collection(), auto())),
            grid_row((script(), badge())),
            // The site's two buttons need the width of both columns.
            grid_row((site().grid_span(2),)),
        ))
        .row_spacing(4.0)
        .column_spacing(28.0)
        .any()
    };
    let actions = row((
        button(res::str::dashboard_refresh_now())
            .action(move || daynews_core::refresh_feed(feed))
            .enabled(move || {
                daynews_core::state().refresh_progress.get().is_none()
                    && scope.get() == Scope::Feed(feed)
            })
            .id(day::id!(dashboard_refresh_now)),
        button(res::str::unsubscribe_feed())
            .action(move || unsubscribe(feed))
            .id(day::id!(dashboard_unsubscribe)),
    ))
    .spacing(Space::S);
    card(
        column((
            form((rows,)).grow(Dimension::Width),
            schedule(data, clock),
            failures(data, clock),
            label(move || policy(data))
                .font(Font::Caption2)
                .color(theme::TEXT_MUTED)
                .grow(Dimension::Width),
            actions,
        ))
        .spacing(Space::S)
        .align(HAlign::Leading)
        .grow(Dimension::Width),
    )
    .any()
}

/// Confirm, then unsubscribe from `feed`; the overview moves on to All Unread.
fn unsubscribe(feed: u64) {
    let name = daynews_core::state().feeds.with_untracked(|feeds| {
        feeds
            .iter()
            .find(|f| f.id == feed)
            .map(|f| f.title.clone())
            .unwrap_or_default()
    });
    day::task(async move {
        let confirmed = confirm(res::str::unsubscribe_feed_title(name.as_str()))
            .message(res::str::unsubscribe_feed_message())
            .confirm_label(res::str::unsubscribe())
            .destructive()
            .present()
            .await;
        if confirmed {
            daynews_core::unsubscribe(feed);
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
enum WordState {
    Selected,
    Available,
    Unavailable,
    Pending,
}

/// The highest-scoring words in the current scope. Selected words filter the timeline together.
fn words_card(
    words: Signal<Option<Vec<daynews_db::dashboard::CloudWord>>>,
    scope: Signal<Scope>,
    local_day: Signal<i64>,
) -> AnyPiece {
    let scene = daynews_core::scene();
    let filter = scene.search;
    let matches = Signal::new(None);
    daynews_core::watch_cloud_matches(scope, local_day, words, matches);
    let states = Memo::new(move || {
        let scope = scope.get();
        let filter = filter.get();
        let selected = filter.selected_words();
        let chosen: std::collections::HashSet<_> = selected
            .iter()
            .map(|w| daynews_db::dashboard::fold(w))
            .collect();
        words.with(|words| {
            matches.with(|answer| {
                let answer = answer
                    .as_ref()
                    .filter(|a| a.scope == scope && a.selected == selected);
                words
                    .iter()
                    .flatten()
                    .map(|word| {
                        if chosen.contains(&daynews_db::dashboard::fold(&word.word)) {
                            WordState::Selected
                        } else if selected.is_empty() {
                            WordState::Available
                        } else {
                            match answer {
                                Some(a) if a.available.contains(&word.word) => WordState::Available,
                                Some(_) => WordState::Unavailable,
                                None => WordState::Pending,
                            }
                        }
                    })
                    .collect::<Vec<_>>()
            })
        })
    });
    let interactive = move |i: usize| {
        states.with(|s| matches!(s.get(i), Some(WordState::Selected | WordState::Available)))
    };
    let hovered: Signal<Option<usize>> = Signal::new(None);
    // The placement for the last words and size drawn: a hover redraws the canvas, and the
    // spiral search is the expensive part.
    let placed: Rc<std::cell::RefCell<Option<CloudKey>>> = Rc::default();
    let at = {
        let placed = placed.clone();
        move |point: Point| {
            placed.borrow().as_ref().and_then(|(_, _, _, words)| {
                words
                    .iter()
                    .find(|w| contains(&w.frame, point))
                    .map(|w| w.index)
            })
        }
    };
    let tap = at.clone();
    card(
        column((
            label(res::str::dashboard_words_title())
                .preset(&HEADLINE)
                .color(theme::TEXT)
                .a11y(|a| a.role(Role::Heading(2))),
            when(
                move || words.with(|w| w.as_ref().is_some_and(|w| !w.is_empty())),
                || {
                    label(res::str::dashboard_words_note())
                        .preset(&CAPTION)
                        .color(theme::TEXT_MUTED)
                },
            ),
            when(
                move || words.with(|w| w.as_ref().is_some_and(|w| w.is_empty())),
                move || {
                    label(res::str::dashboard_words_empty())
                        .font(Font::Footnote)
                        .color(theme::TEXT_MUTED)
                },
            ),
            canvas(move |d, size| {
                let Some(list) = words.get() else {
                    return;
                };
                let style = CloudStyle {
                    across_and_up: crate::settings::WORD_CLOUD_LAYOUT.get()
                        != crate::settings::WORD_CLOUD_1D,
                    family: Some(crate::settings::WORD_CLOUD_FONT.get())
                        .filter(|family| !family.is_empty()),
                };
                let mut cache = placed.borrow_mut();
                if cache
                    .as_ref()
                    .is_none_or(|(w, s, st, _)| (w, *s, st) != (&list, size, &style))
                {
                    let measure = |text: &str, size: f64, weight: FontWeight| {
                        day::measure_text(text, size, &style.font(weight))
                    };
                    let layout = cloud_layout(&list, size, style.across_and_up, &measure);
                    *cache = Some((list.clone(), size, style.clone(), layout));
                }
                let Some((_, _, _, layout)) = cache.as_ref() else {
                    return;
                };
                let accent = accent(scope.get());
                let hover = hovered.get();
                let states = states.get();
                for word in layout {
                    let text = &list[word.index].word;
                    let state = states
                        .get(word.index)
                        .copied()
                        .unwrap_or(WordState::Pending);
                    let chosen = state == WordState::Selected;
                    let lit =
                        chosen || (state == WordState::Available && hover == Some(word.index));
                    if lit {
                        d.fill(
                            Shape::RoundedRect(word.frame.inset(-3.0), 5.0),
                            accent.with_alpha(if chosen { 0.30 } else { 0.14 }),
                        );
                    }
                    let text_style = TextStyle {
                        size: word.size,
                        color: if state == WordState::Unavailable {
                            theme::TEXT_MUTED.with_alpha(0.46)
                        } else if lit {
                            accent
                        } else {
                            cloud_color(word.index, text, word.weight, accent)
                        },
                        font: style.font(word.font_weight()),
                        ..Default::default()
                    };
                    if word.vertical {
                        // Reading upward from the box's bottom-leading corner: a quarter turn
                        // back, so the word's run along x goes up the screen.
                        let frame = word.frame;
                        d.transformed(
                            Affine::rotate(-Angle::QUARTER)
                                .then(Affine::translate(frame.min_x(), frame.max_y())),
                            |d| d.text(text, Point::new(0.0, 0.0), text_style),
                        );
                    } else {
                        d.text(text, word.frame.origin, text_style);
                    }
                }
            })
            .id(day::id!(dashboard_word_cloud))
            .on_tap_at(move |point| {
                if let Some(index) = tap(point)
                    && interactive(index)
                    && let Some(word) =
                        words.with_untracked(|w| w.as_ref().and_then(|w| w.get(index)).cloned())
                {
                    let mut query = filter.get_untracked();
                    query.toggle_word(&word.word);
                    scene.set_filter(query);
                }
            })
            .on_hover(move |point| hovered.set_if_changed(point.and_then(&at)))
            .cursor(move || {
                if hovered.get().is_some_and(interactive) {
                    Cursor::Pointer
                } else {
                    Cursor::Default
                }
            })
            // The selection filters the article list, and the canvas shows it only by color.
            .a11y(move |a| {
                a.label(res::str::dashboard_words_title()).value(move || {
                    let selected = filter.get().selected_words().join(", ");
                    if selected.is_empty() {
                        String::new()
                    } else {
                        res::str::dashboard_words_selected(selected).format()
                    }
                })
            })
            .grow(Dimension::Both),
        ))
        .spacing(4.0)
        .align(HAlign::Leading)
        .grow(Dimension::Both),
    )
    .any()
}

/// The words, the size and the style last drawn, and the placement drawn from them.
type CloudKey = (
    Vec<daynews_db::dashboard::CloudWord>,
    Size,
    CloudStyle,
    Vec<PlacedWord>,
);

/// How the reader has the word cloud set (Settings ▸ Articles): words across and up, or across
/// only, and in which face.
#[derive(Clone, Debug, PartialEq)]
struct CloudStyle {
    across_and_up: bool,
    /// A bundled display family, or `None` for the system face.
    family: Option<String>,
}
impl CloudStyle {
    /// The face for a word of `weight`. The bundled display faces ship one weight each, and a
    /// synthesized bold smears them, so only the system face varies its weight with the size.
    fn font(&self, weight: FontWeight) -> CanvasFont {
        CanvasFont {
            family: self.family.clone(),
            weight: self.family.is_none().then_some(weight),
            ..Default::default()
        }
    }
}

/// One word placed in the cloud: which word, its box, its type size, and its share of the
/// cloud's range from least to most frequent (`0.0..=1.0`).
#[derive(Clone, Debug, PartialEq)]
struct PlacedWord {
    index: usize,
    /// The word's box on screen: its line box, or that box turned upright for a word set
    /// vertically.
    frame: Rect,
    size: f64,
    weight: f64,
    vertical: bool,
}
impl PlacedWord {
    fn font_weight(&self) -> FontWeight {
        cloud_weight(self.weight)
    }
}

fn cloud_weight(weight: f64) -> FontWeight {
    if weight > 0.6 {
        FontWeight::Bold
    } else if weight > 0.25 {
        FontWeight::Semibold
    } else {
        FontWeight::Medium
    }
}

fn contains(frame: &Rect, point: Point) -> bool {
    point.x >= frame.min_x()
        && point.x <= frame.max_x()
        && point.y >= frame.min_y()
        && point.y <= frame.max_y()
}

/// A word's color: the scope's accent for the few largest, then a small set of hues that sit
/// well together on the dashboard's cards, chosen by the word itself so a word keeps its color
/// from one visit to the next. Smaller words are a little lighter, so the large ones lead.
fn cloud_color(index: usize, word: &str, weight: f64, accent: Ink) -> Ink {
    const HUES: [(u32, u32); 5] = [
        (0x1F7A8C, 0x5EC4D6),
        (0x6D4AC4, 0xB49BFF),
        (0xC2410C, 0xF59E62),
        (0x2F7D46, 0x7BCB8A),
        (0xB0236A, 0xF472B6),
    ];
    let base = if index < 3 {
        accent
    } else {
        let (light, dark) = HUES[(word_hash(word) % HUES.len() as u64) as usize];
        Ink::adaptive(Color::hex(light), Color::hex(dark))
    };
    base.with_alpha(0.7 + 0.3 * weight)
}

fn word_hash(word: &str) -> u64 {
    // FNV-1a: stable across runs and platforms, unlike the standard library's hasher.
    word.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Lay `words` (highest score first) out in `area` the way Wordle and d3-cloud do. Each word,
/// largest first, starts at the middle and walks out along an Archimedean spiral, stretched to
/// the area's shape, until its box overlaps no word already placed; its starting angle comes
/// from the word, so the cloud is organic but the same every time. `across_and_up` sets about
/// two words in five upright (the largest always reads across); at each step of the spiral a
/// word tries its own direction and then the other, which packs the cloud tighter than either
/// direction alone. Type size follows the square
/// root of a word's normalized score, so the middle of the range
/// stays legible. When the larger words cannot all find room, the whole cloud shrinks and is
/// placed again; the smallest words are left out last.
fn cloud_layout(
    words: &[daynews_db::dashboard::CloudWord],
    area: Size,
    across_and_up: bool,
    measure: &dyn Fn(&str, f64, FontWeight) -> TextMetrics,
) -> Vec<PlacedWord> {
    const MIN_SIZE: f64 = 10.0;
    const PADDING: f64 = 2.0;
    if words.is_empty() || area.width < 40.0 || area.height < 24.0 {
        return Vec::new();
    }
    let (low, high) = words.iter().fold((u64::MAX, 0), |(lo, hi), w| {
        (lo.min(w.score), hi.max(w.score))
    });
    let range = (high - low).max(1) as f64;
    let weights: Vec<f64> = words
        .iter()
        .map(|w| ((w.score - low) as f64 / range).sqrt())
        .collect();
    // The words that must fit before the cloud is allowed to drop any: the larger ones.
    let required = words.len().min(24).max(words.len() * 2 / 3);
    // A feed's cloud can fill a tall page, so the largest word starts from the area's size,
    // not a fixed cap; the passes below shrink it until the larger words all fit.
    let mut largest = (area.height * 0.24)
        .min(area.width * 0.14)
        .clamp(18.0, 120.0);
    let mut best = Vec::new();
    for _ in 0..10 {
        let smallest = MIN_SIZE.min(largest * 0.4);
        let mut placed: Vec<PlacedWord> = Vec::new();
        let mut complete = true;
        for (index, word) in words.iter().enumerate() {
            let weight = weights[index];
            let size = smallest + (largest - smallest) * weight;
            let metrics = measure(&word.word, size, cloud_weight(weight));
            let box_size = Size::new(metrics.width + PADDING, metrics.height + PADDING);
            let seed = word_hash(&word.word);
            let upright = across_and_up && index > 0 && seed % 5 < 2;
            match spiral_place(&placed, box_size, area, seed, upright, across_and_up) {
                Some((frame, vertical)) => placed.push(PlacedWord {
                    index,
                    frame: frame.inset(PADDING / 2.0),
                    size,
                    weight,
                    vertical,
                }),
                None if index < required => {
                    complete = false;
                    break;
                }
                None => {}
            }
        }
        if complete {
            return placed;
        }
        if placed.len() > best.len() {
            best = placed;
        }
        largest *= 0.86;
    }
    best
}

/// The first box along the spiral from `area`'s middle that stays inside `area` and overlaps
/// nothing in `placed`: `size` across, or turned upright when `upright`, and when `either`, the
/// other way too where the preferred way does not fit. Answers the box and whether it is upright.
fn spiral_place(
    placed: &[PlacedWord],
    size: Size,
    area: Size,
    seed: u64,
    upright: bool,
    either: bool,
) -> Option<(Rect, bool)> {
    let center = Point::new(area.width / 2.0, area.height / 2.0);
    let stretch = (area.width / area.height).clamp(0.5, 4.0);
    let start = (seed % 360) as f64 * std::f64::consts::PI / 180.0;
    let limit = (area.width.hypot(area.height)) / 2.0;
    // The box most recently in the way is the likeliest to be in the way again (Wordle's
    // cache), so it is tried first.
    let mut last_hit: Option<usize> = None;
    let mut theta: f64 = 0.0;
    loop {
        let radius = 2.0 * theta;
        if radius > limit {
            return None;
        }
        let angle = theta + start;
        let at = Point::new(
            center.x + radius * angle.cos() * stretch.sqrt(),
            center.y + radius * angle.sin() / stretch.sqrt(),
        );
        // Step about two points along the curve, whatever the radius.
        theta += (2.0 / radius.max(1.0)).min(0.5);
        let ways: &[bool] = match (upright, either) {
            (true, true) => &[true, false],
            (false, true) => &[false, true],
            (true, false) => &[true],
            (false, false) => &[false],
        };
        for &vertical in ways {
            let (w, h) = if vertical {
                (size.height, size.width)
            } else {
                (size.width, size.height)
            };
            let candidate = Rect::new(at.x - w / 2.0, at.y - h / 2.0, w, h);
            if candidate.min_x() < 0.0
                || candidate.min_y() < 0.0
                || candidate.max_x() > area.width
                || candidate.max_y() > area.height
            {
                continue;
            }
            if let Some(i) = last_hit
                && placed[i].frame.intersects(&candidate)
            {
                continue;
            }
            match placed.iter().position(|p| p.frame.intersects(&candidate)) {
                Some(i) => last_hit = Some(i),
                None => return Some((candidate, vertical)),
            }
        }
    }
}

/// The header, refresh card, metrics and word cloud share one layout across all scopes.
struct DashboardPieces([AnyPiece; 4]);
impl Piece for DashboardPieces {
    fn build(self, cx: &mut BuildCx) -> day::RNode {
        let node = cx.native(
            day_spec::kinds::CONTAINER,
            &day_spec::props::ContainerProps {
                clips: true,
                ..Default::default()
            },
            Rc::new(DashboardLayout),
            Flex::default(),
            Boundary::No,
        );
        cx.under(node, |cx| {
            for child in self.0 {
                child.build(cx);
            }
        });
        node
    }
}
struct DashboardLayout;

/// The refresh card keeps its measured height. The word cloud fills the remaining width and height.
fn regions(size: Size, details: f64) -> [Rect; 4] {
    let w = size.width.max(0.0);
    let h = size.height.max(0.0);
    let gap = 10.0_f64.min(h / 50.0).min(w / 4.0);
    let hero = (if w < 480.0 { 100.0_f64 } else { 112.0_f64 }).min(h * 0.15);
    let metrics = 62.0_f64.min(h * 0.08);
    let details = details.clamp(0.0, (h - hero - metrics - 3.0 * gap).max(0.0));
    let card_y = hero + gap;
    let metrics_y = card_y + details + gap;
    let cloud_y = metrics_y + metrics + gap;
    [
        Rect::new(0.0, 0.0, w, hero),
        Rect::new(0.0, card_y, w, details),
        Rect::new(0.0, metrics_y, w, metrics),
        Rect::new(0.0, cloud_y, w, (h - cloud_y).max(0.0)),
    ]
}

/// The word cloud's least height, its card's heading included, before the dashboard scrolls.
const MIN_CLOUD: f64 = 180.0;

fn min_height(width: f64, details: f64) -> f64 {
    // The header, gaps and metrics grow with the viewport until they reach their caps.
    let (mut low, mut high) = (MIN_CLOUD, MIN_CLOUD + details + 112.0 + 62.0 + 30.0);
    while high - low > 1.0 {
        let mid = (low + high) / 2.0;
        if regions(Size::new(width, mid), details)[3].size.height < MIN_CLOUD {
            low = mid;
        } else {
            high = mid;
        }
    }
    high.ceil()
}

fn details_height(cx: &mut dyn LayoutOps, children: &[day::RNode], width: f64) -> f64 {
    children.get(1).map_or(0.0, |&card| {
        cx.measure_child(
            card,
            Proposal {
                width: Some(width),
                height: None,
            },
        )
        .height
    })
}

impl Layout for DashboardLayout {
    fn measure(&self, cx: &mut dyn LayoutOps, children: &[day::RNode], p: Proposal) -> Size {
        let width = p.width.unwrap_or(680.0);
        let details = details_height(cx, children, width);
        let size = Size::new(
            width,
            p.height.unwrap_or_else(|| min_height(width, details)),
        );
        for (&child, rect) in children.iter().zip(regions(size, details)) {
            cx.measure_child(child, Proposal::exact(rect.size));
        }
        size
    }
    fn place(&self, cx: &mut dyn LayoutOps, children: &[day::RNode], bounds: Rect) {
        let details = details_height(cx, children, bounds.size.width);
        for (&child, rect) in children.iter().zip(regions(bounds.size, details)) {
            cx.place_child(child, rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(n: usize) -> Vec<daynews_db::dashboard::CloudWord> {
        (0..n)
            .map(|i| daynews_db::dashboard::CloudWord {
                word: format!("word{i}{}", "x".repeat(i % 7)),
                score: (n - i) as u64 * 3,
            })
            .collect()
    }

    /// A stand-in for the toolkit's measurement: Day's own approximation.
    fn measure(text: &str, size: f64, _: FontWeight) -> TextMetrics {
        TextMetrics::approximate(text, size)
    }

    #[test]
    fn word_cloud_words_stay_inside_and_never_overlap() {
        for (area, across_and_up) in [
            (Size::new(560.0, 220.0), true),
            (Size::new(560.0, 220.0), false),
            (Size::new(300.0, 120.0), true),
        ] {
            let placed = cloud_layout(&words(60), area, across_and_up, &measure);
            assert!(placed.len() >= 20, "{} words placed", placed.len());
            for (i, a) in placed.iter().enumerate() {
                assert!(a.frame.min_x() >= -0.001 && a.frame.min_y() >= -0.001);
                assert!(a.frame.max_x() <= area.width + 0.001);
                assert!(a.frame.max_y() <= area.height + 0.001);
                for b in &placed[i + 1..] {
                    assert!(!a.frame.intersects(&b.frame), "{a:?} overlaps {b:?}");
                }
            }
            // The most frequent word is placed, reading across.
            assert!(placed.iter().any(|w| w.index == 0 && !w.vertical));
            assert_eq!(
                placed.iter().any(|w| w.vertical),
                across_and_up,
                "upright words only in the two-dimensional layout"
            );
        }
    }
    #[test]
    fn every_overview_keeps_its_refresh_card_and_scrolls_before_the_cloud_collapses() {
        for width in [280.0, 390.0, 900.0] {
            // A smart feed's schedule card and individual feed forms at different widths.
            for details in [76.0, 160.0, 420.0] {
                let min = min_height(width, details);
                for height in [min, min + 350.0] {
                    let [hero, refresh, metrics, cloud] =
                        regions(Size::new(width, height), details);
                    assert_eq!(refresh.size.height, details);
                    assert!(refresh.min_y() > hero.max_y());
                    assert!(metrics.min_y() > refresh.max_y());
                    assert!(cloud.min_y() > metrics.max_y());
                    assert_eq!(cloud.size.width, width);
                    assert_eq!(cloud.max_y(), height);
                    assert!(cloud.size.height >= MIN_CLOUD);
                }
                assert!(regions(Size::new(width, min - 2.0), details)[3].size.height < MIN_CLOUD);
            }
        }
    }

    #[test]
    fn dashboard_regions_fit_small_and_large_viewports_without_overlap() {
        for (width, height, details) in [0.0, 280.0, 390.0, 640.0, 1000.0]
            .into_iter()
            .flat_map(|w| [0.0, 300.0, 550.0, 800.0, 1200.0].map(move |h| (w, h)))
            .flat_map(|(w, h)| [(w, h, 76.0), (w, h, 96.0), (w, h, 400.0)])
        {
            let boxes = regions(Size::new(width, height), details);
            for rect in &boxes {
                assert!(rect.origin.x >= 0.0 && rect.origin.y >= 0.0);
                assert!(rect.size.width >= 0.0 && rect.size.height >= 0.0);
                assert!(rect.origin.x + rect.size.width <= width + 0.0001);
                assert!(rect.origin.y + rect.size.height <= height + 0.0001);
            }
            for a in 0..boxes.len() {
                for b in a + 1..boxes.len() {
                    let x = (boxes[a].origin.x + boxes[a].size.width)
                        .min(boxes[b].origin.x + boxes[b].size.width)
                        - boxes[a].origin.x.max(boxes[b].origin.x);
                    let y = (boxes[a].origin.y + boxes[a].size.height)
                        .min(boxes[b].origin.y + boxes[b].size.height)
                        - boxes[a].origin.y.max(boxes[b].origin.y);
                    assert!(x <= 0.0001 || y <= 0.0001, "overlapping dashboard regions");
                }
            }
        }
    }
}
