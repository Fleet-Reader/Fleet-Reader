// SPDX-License-Identifier: GPL-2.0-or-later
//! Managing subscriptions: add by URL, import/export OPML, and per-feed actions.

use crate::theme;
use day::prelude::*;

fn feed_parts(input: &str) -> Option<(&str, &str)> {
    input.trim().split_once(':').filter(|(scheme, _)| {
        ["feed", "feeds", "rss", "atom", "web+feed"]
            .iter()
            .any(|s| s.eq_ignore_ascii_case(scheme))
    })
}

fn subscription_url(input: &str) -> Option<String> {
    // Publishers use both feed:https://host and feed://https://host. Unwrap once,
    // before parsing the inner address, so the transport never becomes the host.
    let (address, default_scheme) = match feed_parts(input) {
        Some((scheme, rest)) => {
            let default = if scheme.eq_ignore_ascii_case("feeds") {
                "https"
            } else if scheme.eq_ignore_ascii_case("feed") || rest.starts_with("//") {
                "http"
            } else {
                "https"
            };
            (rest.strip_prefix("//").unwrap_or(rest), default)
        }
        None => (input.trim(), "https"),
    };
    if address.is_empty() || address.starts_with(['/', '\\']) {
        return None;
    }
    // A bare hostname with a port can parse as an opaque URL scheme. Preserve that input
    // convenience while rejecting actual non-web protocols and embedded credentials.
    let bare_port = address.split_once(':').is_some_and(|(_, rest)| {
        rest.split(['/', '?', '#'])
            .next()
            .is_some_and(|port| port.parse::<u16>().is_ok())
    });
    if !bare_port
        && !matches!(
            url::Url::parse(address),
            Err(url::ParseError::RelativeUrlWithoutBase)
        )
    {
        return daynews_feed::discovery::web_url(address).map(|u| u.to_string());
    }
    daynews_feed::discovery::web_url(&format!("{default_scheme}://{address}"))
        .map(|u| u.to_string())
}

/// Only the manual entry field accepts an unprefixed hostname.
fn incoming_url(input: &str) -> Option<String> {
    if feed_parts(input).is_some() {
        subscription_url(input)
    } else {
        daynews_feed::discovery::web_url(input).map(|u| u.to_string())
    }
}

/// Window-owned subscription sheet shared by File > New Feed and URL activation.
#[derive(Clone, Copy)]
pub struct SubscriptionSheet {
    open: Signal<Option<String>>,
}
impl Ambient for SubscriptionSheet {
    fn create() -> Self {
        Self {
            open: Signal::new(None),
        }
    }
}
/// Whether the library has loaded and holds no subscriptions. False while it is still
/// opening, so an established library never flashes the first-run offer.
pub fn library_is_empty() -> bool {
    let state = daynews_core::state();
    state.loaded.get() && state.feeds.with(Vec::is_empty)
}

/// One recommended feed's switch in the first-run offer: on when the reader turned it on, or
/// when the reader has not touched it and the list marks it a starter.
#[derive(Clone)]
struct Picked {
    id: String,
    starter: bool,
    choices: Signal<std::collections::BTreeMap<String, bool>>,
}
impl day::reactive::Binding<bool> for Picked {
    fn read(&self) -> bool {
        self.choices
            .with(|c| c.get(&self.id).copied())
            .unwrap_or(self.starter)
    }
    fn peek(&self) -> bool {
        self.choices
            .with_untracked(|c| c.get(&self.id).copied())
            .unwrap_or(self.starter)
    }
    fn write(&self, on: bool) {
        self.choices.update(|c| {
            c.insert(self.id.clone(), on);
        });
    }
}

/// The first-run offer under an empty timeline: the feeds recommended for the reader's
/// languages, a feed of the reader's own, or a subscription list from another reader.
pub fn welcome() -> impl Piece {
    use day::reactive::Binding;
    let recommended = crate::recommended::Recommendations::app().feeds;
    let choices = Signal::new(std::collections::BTreeMap::<String, bool>::new());
    let picked = move |feed: &crate::recommended::Recommended| Picked {
        id: feed.id.clone(),
        starter: feed.starter,
        choices,
    };
    column((
        label(crate::res::str::welcome_title())
            .font(Font::Headline)
            .a11y(|a| a.role(Role::Heading(2)))
            .id(day::id!(welcome_title)),
        label(crate::res::str::welcome_note())
            .font(Font::Body)
            .color(theme::TEXT_MUTED)
            .id(day::id!(welcome_note)),
        each(
            items(
                move || recommended.get(),
                |feed: &crate::recommended::Recommended| feed.id.clone(),
            ),
            move |slot| {
                let feed = slot.get();
                let id = feed.id.clone();
                let note = match &feed.category {
                    Some(category) if feed.description.is_empty() => category.clone(),
                    Some(category) => format!("{category} · {}", feed.description),
                    None => feed.description.clone(),
                };
                row((
                    column((
                        label(feed.title.clone()).font(Font::Headline).max_lines(1),
                        label(note)
                            .font(Font::Footnote)
                            .color(theme::TEXT_MUTED)
                            .max_lines(2),
                    ))
                    .spacing(2.0)
                    .align(HAlign::Leading)
                    .grow(Dimension::Width),
                    // A bare switch has no name of its own: give it the feed's.
                    toggle(picked(&feed))
                        .a11y({
                            let name = feed.title.clone();
                            move |a| a.label(name)
                        })
                        .id(day::id!(welcome_feed, id)),
                ))
                .spacing(Space::S)
                .grow(Dimension::Width)
            },
        ),
        button(crate::res::str::welcome_starter())
            .prominent()
            .enabled(move || recommended.with(|feeds| feeds.iter().any(|f| picked(f).read())))
            .action(move || {
                for feed in recommended.get_untracked() {
                    if picked(&feed).peek() {
                        daynews_core::subscribe(&feed.url);
                    }
                }
            })
            .id(day::id!(welcome_starter))
            .grow(Dimension::Width),
        button(crate::res::str::menu_new_feed())
            .action(begin_new_feed)
            .id(day::id!(welcome_new_feed))
            .grow(Dimension::Width),
        button(crate::res::str::menu_import())
            .action(import_opml)
            .id(day::id!(welcome_import))
            .grow(Dimension::Width),
    ))
    .spacing(Space::M)
    .padding(Space::L)
    .grow(Dimension::Width)
}

pub fn begin_new_feed() {
    if daynews_core::try_scene().is_none() {
        return;
    }
    let Some(sheet) = SubscriptionSheet::try_ambient().or_else(SubscriptionSheet::focused) else {
        return;
    };
    let clipboard = day::clipboard::read(&["text/plain", "text/uri-list"]);
    day::task(async move {
        // A clipboard suggestion is optional. A slow provider or permission prompt must
        // not keep the subscription form closed, and late data must not replace typed input.
        let initial = clipboard_feed_url(clipboard, day::sleep(200)).await;
        sheet.open.set(Some(initial));
    });
}

async fn clipboard_feed_url(
    clipboard: day::clipboard::ClipboardFuture<Option<day::clipboard::Representation>>,
    deadline: impl std::future::Future<Output = ()>,
) -> String {
    use futures_util::future::{Either, select};
    futures_util::pin_mut!(deadline);
    let result = match select(clipboard, deadline).await {
        Either::Left((result, _)) => result.ok().flatten(),
        Either::Right(_) => None,
    };
    result
        .and_then(|r| String::from_utf8(r.bytes.as_ref().clone()).ok())
        .and_then(|s| incoming_url(&s))
        .unwrap_or_default()
}

async fn verify_url(input: &str) -> Result<(String, daynews_feed::FeedUpdate), ()> {
    if input.starts_with("asset:") {
        let feed = daynews_core::preview_feed(input).await.map_err(|_| ())?;
        return Ok((
            input.into(),
            daynews_feed::FeedUpdate::Modified(feed, Default::default(), None),
        ));
    }
    let normalized = subscription_url(input).ok_or(())?;
    let discovered = daynews_feed::discovery::discover(&normalized)
        .await
        .map_err(|_| ())?;
    match discovered {
        daynews_feed::discovery::Discovery::Feed { url, update } => Ok((url, *update)),
        daynews_feed::discovery::Discovery::Candidates(options) => {
            let url = if options.len() == 1 {
                options[0].url.clone()
            } else {
                if options.is_empty() {
                    return Err(());
                }
                let mut dialog = Alert::new(crate::res::str::subscribe_choose())
                    .message(crate::res::str::subscribe_choose_note());
                for option in options {
                    let label = option
                        .title
                        .as_deref()
                        .map(|title| {
                            crate::res::str::subscribe_candidate(
                                crate::res::str::SubscribeCandidate {
                                    title,
                                    url: option.url.as_str(),
                                },
                            )
                            .format()
                        })
                        .unwrap_or_else(|| option.url.clone());
                    dialog = dialog.button(label, option.url);
                }
                dialog
                    .cancel(crate::res::str::cancel_action())
                    .await
                    .ok_or(())?
            };
            match daynews_feed::discovery::discover(&url)
                .await
                .map_err(|_| ())?
            {
                daynews_feed::discovery::Discovery::Feed { url, update } => Ok((url, *update)),
                _ => Err(()),
            }
        }
    }
}
pub fn subscription_sheet() -> impl Piece {
    let sheet = SubscriptionSheet::ambient();
    day::on_open_url(move |url| {
        if let Some(url) = incoming_url(url) {
            sheet.open.set(Some(url));
            true
        } else if feed_parts(url).is_some() {
            sheet.open.set(Some(url.to_owned()));
            true
        } else {
            false
        }
    });
    day::on_open_files(move |files| {
        if let Some(locator) = files.into_iter().next() {
            day::task(async move {
                // Downloaded feeds usually omit their source URL. Discover from their site;
                // temporary file paths must never become refreshable subscriptions.
                let site = FileUrl::new(locator.clone())
                    .read_limited(16 * 1024 * 1024)
                    .await
                    .ok()
                    .and_then(|bytes| daynews_feed::parse(&bytes, &locator).ok())
                    .and_then(|feed| {
                        feed.source_url
                            .and_then(|s| daynews_feed::discovery::web_url(&s))
                            .or_else(|| {
                                feed.site_url
                                    .and_then(|s| daynews_feed::discovery::web_url(&s))
                            })
                            .map(|u| u.to_string())
                    });
                sheet.open.set(Some(site.unwrap_or_default()));
            });
        }
    });
    cover(sheet.open, move |initial: &String| {
        let sheet_scope = day::reactive::Scope::current();
        let address = Signal::new(initial.clone());
        let busy = Signal::new(false);
        // Only Verify's fetch says it is checking; Subscribe's question has its own dialog.
        let verifying = Signal::new(false);
        let status = Signal::new(String::new());
        let articles = Signal::new(Vec::<daynews_feed::ParsedItem>::new());
        let title = Signal::new(String::new());
        let verified_input = Signal::new(None::<String>);
        let verified = std::rc::Rc::new(std::cell::RefCell::new(
            None::<(String, daynews_feed::FeedUpdate)>,
        ));
        let verify_result = verified.clone();
        let subscribe_result = verified.clone();
        // A verdict describes the address that was checked; it goes when the address does,
        // so an emptied or retyped field never sits under an old failure.
        watch(
            move || address.get(),
            move |_, _| {
                if !busy.get_untracked() && verified_input.get_untracked().is_none() {
                    status.set(String::new());
                }
            },
        );
        // A verdict lands in a caption away from the Verify button; speak it.
        watch(
            move || status.get(),
            |text, _| {
                if !text.is_empty() {
                    announce(text);
                }
            },
        );
        column((
            // The sheet's actions sit beside its title, where a phone's keyboard can't cover them.
            row((
                button(crate::res::str::cancel_action())
                    .action(move || sheet.open.set(None))
                    .id(day::id!(feed_cancel)),
                spacer().grow(Dimension::Width),
                label(crate::res::str::new_feed_title())
                    .font(Font::Headline)
                    .a11y(|a| a.role(Role::Heading(1)))
                    .id(day::id!(subscription_title)),
                spacer().grow(Dimension::Width),
                button(crate::res::str::subscribe_action())
                    .enabled(move || {
                        !busy.get() && verified_input.get().as_deref() == Some(address.get().trim())
                    })
                    .action(move || {
                        let Some((url, update)) = subscribe_result.borrow_mut().take() else {
                            return;
                        };
                        busy.set(true);
                        let unchosen = subscribe_result.clone();
                        day::task(async move {
                            match already_subscribed(&url, &update).await {
                                Proceed::Subscribe => {}
                                Proceed::Show(feed) => {
                                    select_subscribed_feed(feed).await;
                                    if sheet_scope.is_alive() {
                                        busy.set(false);
                                    }
                                    sheet.open.set(None);
                                    return;
                                }
                                // The preview stays, ready for Subscribe again.
                                Proceed::Cancel => {
                                    *unchosen.borrow_mut() = Some((url, update));
                                    busy.set(false);
                                    return;
                                }
                            }
                            match daynews_core::subscribe_discovered(url, update).await {
                                Ok(feed) => {
                                    // Keep this task's scope alive until the feed projection
                                    // settles. Dismissing the cover first disposes its child
                                    // observer on DOM and can leave the old scope selected.
                                    select_subscribed_feed(feed).await;
                                    if sheet_scope.is_alive() {
                                        busy.set(false);
                                    }
                                    sheet.open.set(None);
                                    return;
                                }
                                Err(_) => {
                                    verified_input.set(None);
                                    status.set(crate::res::str::subscribe_failed().format());
                                }
                            }
                            busy.set(false);
                        });
                    })
                    .id(day::id!(feed_subscribe)),
            ))
            .spacing(Space::S),
            label(crate::res::str::subscribe_preview_note()).font(Font::Footnote),
            row((
                text_field(address)
                    .input_purpose(InputPurpose::Url)
                    .placeholder(crate::res::str::subscribe_placeholder())
                    .a11y(|a| a.label(crate::res::str::subscribe_placeholder()))
                    .id(day::id!(feed_url))
                    .grow(Dimension::Width),
                button(crate::res::str::subscribe_verify())
                    .enabled(move || !busy.get() && !address.get().trim().is_empty())
                    .action(move || {
                        busy.set(true);
                        verifying.set(true);
                        status.set(String::new());
                        articles.set(Vec::new());
                        verified_input.set(None);
                        verify_result.borrow_mut().take();
                        let input = address.get_untracked().trim().to_owned();
                        let result = verify_result.clone();
                        let task = day::task(async move {
                            match verify_url(&input).await {
                                Ok((url, update)) if address.get_untracked().trim() == input => {
                                    if let daynews_feed::FeedUpdate::Modified(feed, _, _) = &update
                                    {
                                        title
                                            .set(feed.title.clone().unwrap_or_else(|| url.clone()));
                                        articles.set(feed.items.clone());
                                    }
                                    *result.borrow_mut() = Some((url, update));
                                    verified_input.set(Some(input));
                                    status.set(
                                        crate::res::str::subscribe_preview_ready(
                                            articles.with_untracked(|a| a.len()) as f64,
                                        )
                                        .format(),
                                    );
                                }
                                Ok(_) => (),
                                Err(()) => status.set(crate::res::str::subscribe_failed().format()),
                            }
                            busy.set(false);
                            verifying.set(false);
                        });
                        sheet_scope.on_cleanup(move || task.abort());
                    })
                    .id(day::id!(feed_verify)),
            ))
            .spacing(Space::S),
            when(
                move || verifying.get(),
                || label(crate::res::str::subscribe_verifying()).id(day::id!(feed_verifying)),
            ),
            label(move || status.get())
                .font(Font::Footnote)
                .id(day::id!(feed_verification_status)),
            label(move || title.get())
                .font(Font::Headline)
                .a11y(|a| a.role(Role::Heading(2)))
                .id(day::id!(feed_preview_title)),
            list(items(move || articles.get(), |a| a.guid.clone()), |slot| {
                column((
                    label(move || slot.with(|a| a.display_title()))
                        .font(Font::Headline)
                        .max_lines(2),
                    label(move || {
                        slot.with(|a| {
                            a.summary
                                .as_deref()
                                .map(daynews_feed::clean)
                                .unwrap_or_default()
                        })
                    })
                    .font(Font::Footnote)
                    .max_lines(2),
                ))
                .align(HAlign::Leading)
                .padding(Space::S)
            })
            .row_height(RowHeight::Uniform(100.0))
            .id(day::id!(feed_preview))
            .grow(Dimension::Both),
        ))
        .spacing(Space::M)
        .align(HAlign::Leading)
        .padding(Space::L)
        .grow(Dimension::Both)
        .id(day::id!(subscription_sheet))
    })
    .sheet()
    .unrouted()
}

/// What to do with a verified feed that may already be in the library.
enum Proceed {
    Subscribe,
    Show(u64),
    Cancel,
}

/// The guard against subscribing to one feed twice. A feed at an address already subscribed
/// (`http` or `https`, with or without `www.` and a trailing slash) is the same feed: the choice
/// is to show it. A feed whose stories mostly arrive already through another subscription is
/// the same feed under a second address (a site's two links to its own feed, or one feed
/// through a sync service and directly): subscribing again asks first. Several feeds of one
/// site, each with stories of its own, pass without a question.
async fn already_subscribed(url: &str, update: &daynews_feed::FeedUpdate) -> Proceed {
    let titled = |feed: u64| {
        daynews_core::state()
            .feeds
            .with_untracked(|feeds| feeds.iter().find(|f| f.id == feed).map(|f| f.title.clone()))
    };
    let key = address_key(url);
    let same_address = daynews_core::state().feeds.with_untracked(|feeds| {
        feeds
            .iter()
            .find(|f| address_key(&f.feed_url) == key)
            .map(|f| (f.id, f.title.clone()))
    });
    if let Some((feed, title)) = same_address {
        return match Alert::new(crate::res::str::subscribe_duplicate_title())
            .message(crate::res::str::subscribe_duplicate(title.as_str()))
            .button(crate::res::str::subscribe_show_existing(), feed)
            .cancel(crate::res::str::cancel_action())
            .await
        {
            Some(feed) => Proceed::Show(feed),
            None => Proceed::Cancel,
        };
    }
    let links: Vec<String> = match update {
        daynews_feed::FeedUpdate::Modified(feed, _, _) => {
            feed.items.iter().filter_map(|i| i.url.clone()).collect()
        }
        _ => Vec::new(),
    };
    let distinct = links.iter().collect::<std::collections::HashSet<_>>().len();
    let Some((feed, shared)) = daynews_core::feeds_with_links(links).await.first().copied() else {
        return Proceed::Subscribe;
    };
    let Some(title) = titled(feed) else {
        return Proceed::Subscribe;
    };
    if distinct == 0 || shared * 2 < distinct {
        return Proceed::Subscribe;
    }
    match Alert::new(crate::res::str::subscribe_same_feed_title())
        .message(crate::res::str::subscribe_same_feed(title.as_str()))
        .button(crate::res::str::subscribe_anyway(), None)
        .button(crate::res::str::subscribe_show_existing(), Some(feed))
        .cancel(crate::res::str::cancel_action())
        .await
    {
        Some(None) => Proceed::Subscribe,
        Some(Some(feed)) => Proceed::Show(feed),
        None => Proceed::Cancel,
    }
}

/// A feed address with what does not tell two feeds apart taken off: the scheme, a leading
/// `www.`, the host's case and a trailing slash.
fn address_key(url: &str) -> String {
    let url = url.trim();
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    format!("{host}/{}", path.trim_end_matches('/'))
}

/// Wait for the committed feed projection and its native sidebar bindings to settle.
/// This also makes an empty source visible when the unread-only filter was active.
async fn select_subscribed_feed(feed: u64) {
    let st = daynews_core::state();
    let Some(sidebar) = crate::site_browser::FeedSelection::current() else {
        return;
    };
    sidebar
        .scene
        .set_filter(daynews_db::ArticleFilter::default());
    let (tx, rx) = day_async::oneshot();
    let sender = std::cell::RefCell::new(Some(tx));
    let ready = day::reactive::Scope::child();
    ready.enter(|| {
        day::reactive::batch(|| {
            day::reactive::Effect::new(move || {
                if st.feeds.with(|feeds| feeds.iter().any(|f| f.id == feed))
                    && let Some(tx) = sender.borrow_mut().take()
                {
                    day::reactive::at_turn_end(move || tx.send(()));
                }
            })
        })
    });
    let visible = rx.await.is_ok();
    ready.dispose();
    if visible {
        sidebar.select_feed(feed);
    }
}

/// Import: pick an `.opml` file and merge its subscriptions in.
pub fn import_opml() {
    day::task(async {
        let Some(url) = open_file()
            .filter(crate::res::str::opml_filter().format(), &["opml", "xml"])
            .await
        else {
            return;
        };
        match url.read() {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).to_string();
                if let Err(e) = daynews_core::import_opml(&text).await {
                    daynews_core::state()
                        .status
                        .set(crate::res::str::opml_import_failed(e.as_str()).format());
                } else {
                    // Newly imported feeds have no articles yet; fetch them straight away so the
                    // app is useful immediately after an import.
                    daynews_core::refresh_all();
                }
            }
            Err(e) => daynews_core::state()
                .status
                .set(crate::res::str::opml_read_failed(e.to_string()).format()),
        }
    });
}

/// Export: write every subscription out as OPML.
pub fn export_opml() {
    day::task(async {
        let text = daynews_core::export_opml();
        // `save_file` takes the bytes up front: the picker writes them itself, which is the only
        // shape that works on the sandboxed platforms (the app never gets a writable path).
        let saved = save_file(text.into_bytes())
            .suggested_name("Fleet-Reader-Subscriptions.opml")
            .filter(crate::res::str::opml_filter().format(), &["opml"])
            .await;
        daynews_core::state().status.set(match saved {
            Some(_) => crate::res::str::opml_exported().format(),
            None => String::new(),
        });
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn feed_addresses_compare_without_scheme_www_case_or_trailing_slash() {
        use super::address_key;
        assert_eq!(
            address_key("https://www.TheRegister.com/headlines.atom"),
            address_key("http://theregister.com/headlines.atom/")
        );
        assert_ne!(
            address_key("https://www.theregister.com/headlines.atom"),
            address_key("https://www.theregister.com/?lab_viewport=rss")
        );
        assert_eq!(
            address_key("asset:demo/kitchen-science.xml"),
            address_key("asset:demo/kitchen-science.xml")
        );
    }
    #[test]
    fn clipboard_suggestion_does_not_wait_past_the_form_deadline() {
        use futures_util::FutureExt;
        use std::future::{pending, ready};

        let slow = super::clipboard_feed_url(Box::pin(pending()), ready(()));
        assert_eq!(slow.now_or_never(), Some(String::new()));

        let fixture = day::clipboard::Representation::new(
            "text/plain",
            b"feed:https://fixture.example/rss".to_vec(),
        );
        let available = super::clipboard_feed_url(Box::pin(ready(Ok(Some(fixture)))), pending());
        assert_eq!(
            available.now_or_never().as_deref(),
            Some("https://fixture.example/rss")
        );
    }

    #[test]
    fn incoming_feed_schemes_preserve_url_data() {
        for (input, expected) in [
            (
                "feed:https://fixture.example/rss?q=a%26b",
                "https://fixture.example/rss?q=a%26b",
            ),
            ("feed://example.org/feed.xml", "http://example.org/feed.xml"),
            ("feed:fixture.example", "http://fixture.example/"),
            ("feeds:fixture.example", "https://fixture.example/"),
            (
                "feed://localhost:28763/direct.xml",
                "http://localhost:28763/direct.xml",
            ),
            (
                " FEED://HTTPS://fixture.example:8443/a%2Fb?q=a%26b#one ",
                "https://fixture.example:8443/a%2Fb?q=a%26b#one",
            ),
            (
                "feeds://http://fixture.example/rss",
                "http://fixture.example/rss",
            ),
            ("feed://fixture.example/rss", "http://fixture.example/rss"),
            (
                "feeds://fixture.example/atom",
                "https://fixture.example/atom",
            ),
            (
                "ATOM:https://fixture.example/feed",
                "https://fixture.example/feed",
            ),
            (
                "web+feed:https://fixture.example/feed",
                "https://fixture.example/feed",
            ),
        ] {
            assert_eq!(super::incoming_url(input).as_deref(), Some(expected));
        }
        for bad in [
            "feed:",
            "feed://",
            "feed:///feed.xml",
            "feed://https://",
            "feed:javascript:alert(1)",
            "feed://file:///tmp/feed",
            "feed://https://user:pass@fixture.example/",
            "fixture.example/feed",
            "feed:https://user:pass@fixture.example/",
            "unknown:https://fixture.example/",
        ] {
            assert!(super::incoming_url(bad).is_none());
        }
    }

    #[test]
    fn subscription_input_accepts_bare_hosts_and_rejects_non_web_urls() {
        for input in [
            "https://fixture.example/feed",
            "fixture.example/feed",
            "localhost:28763/feed",
            "http://127.0.0.1:28763/feed",
        ] {
            assert!(super::subscription_url(input).is_some(), "{input}");
        }
        for input in [
            "file:///tmp/feed",
            "file:/tmp/feed",
            "ftp://fixture.example/feed",
            "javascript:alert(1)",
            "https://user:pass@fixture.example/feed",
            "not a URL",
            "",
        ] {
            assert!(super::subscription_url(input).is_none(), "{input}");
        }
    }
}
