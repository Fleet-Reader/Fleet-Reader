// SPDX-License-Identifier: GPL-2.0-or-later
//! The article pane: a native web view showing the feed's own HTML, wrapped in a readable
//! document of our own so text is legible and matches the app's appearance.

use crate::extensions::Player;
use crate::format::full_date;
use crate::theme;
use day::prelude::*;
use day_piece_webview::{ResourceProvider, ResourceResponse, web_view_resources};
use daynews_core::StoredArticle;

/// Why quoting a string for a script cannot fail.
const STRING_JSON: &str = "a string always serializes to JSON";

fn document(
    a: &StoredArticle,
    primary_url: Option<&str>,
    control_above: bool,
    player: Option<&Player>,
    visible: bool,
) -> String {
    let mut document = document_with_style(
        a,
        primary_url,
        player,
        visible,
        day::dark_mode(),
        &day::reactive::untrack(crate::reader_styles::style),
    );
    if a.url
        .as_deref()
        .and_then(crate::extraction::web_url)
        .is_some()
    {
        let control = format!(
            r#"<div id="reader-load-control"><button type="button" id="reader-load-full" aria-busy="false" aria-expanded="false" aria-controls="reader-full-slot" onclick="document.getElementById('reader-load-link').click()"><span class="reader-load-label">{}</span><span class="reader-spinner" aria-hidden="true"></span><svg class="reader-download" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 5 6 6 6-6M6 12l6 6 6-6"/></svg></button><button type="button" id="reader-load-error" hidden aria-haspopup="dialog" aria-label="{}" onclick="document.getElementById('reader-error-link').click()"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3 2 21h20L12 3Z M12 9v5 M12 17v.1"/></svg></button><span id="reader-error-status" role="status" class="reader-sr-only"></span><a hidden id="reader-error-link" href="day-news-reader://error/{}"></a><a hidden id="reader-load-link" href="day-news-reader://load/{}"></a><a hidden id="reader-auto-link" href="day-news-reader://auto/{}"></a></div><div id="reader-browse" hidden><span id="reader-browse-note"></span><a id="reader-browse-link" href="day-news-reader://browse/{}">{}</a></div>"#,
            escape(&crate::res::str::reader_load_full().format()),
            escape(&crate::res::str::reader_view_error_details().format()),
            a.id,
            a.id,
            a.id,
            a.id,
            escape(&crate::res::str::reader_browse().format()),
        );
        document = if control_above {
            document.replace(
                "<div id=\"reader-feed-content\">",
                &format!("{control}<div id=\"reader-feed-content\">"),
            )
        } else {
            document.replace(
                "<div id=\"reader-full-slot\"></div>",
                &format!("{control}<div id=\"reader-full-slot\"></div>"),
            )
        };
    }

    document
}

#[cfg(test)]
fn document_in_appearance(a: &StoredArticle, dark: bool) -> String {
    document_with_style(
        a,
        a.url.as_deref(),
        crate::extensions::player(a.url.as_deref()).as_ref(),
        true,
        dark,
        &crate::reader_styles::ReaderStyle::default(),
    )
}

fn document_with_style(
    a: &StoredArticle,
    primary_url: Option<&str>,
    player: Option<&Player>,
    visible: bool,
    dark: bool,
    style: &crate::reader_styles::ReaderStyle,
) -> String {
    let p = theme::palette_for(dark);
    let empty_body = format!(
        "<p><em>{}</em></p>",
        escape(&crate::res::str::reader_no_content().format())
    );
    // Parser summaries are plain text; only content_html is publication markup.
    let summary = a.summary.as_deref().map(escape);
    let body = a
        .content_html
        .as_deref()
        .filter(|body| !body.trim().is_empty())
        .or_else(|| summary.as_deref().filter(|text| !text.trim().is_empty()))
        .unwrap_or(&empty_body);
    let title = a.title.as_deref().filter(|title| !title.trim().is_empty());
    let title = match title {
        Some(title) => escape(title),
        None => escape(&crate::res::str::untitled().format()),
    };
    // Relative images and links in feed HTML resolve against the publication, not our
    // application resource address. Only web URLs are suitable document bases.
    let base = a
        .url
        .as_deref()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
        .map(|url| format!(r#"<base href="{}">"#, escape(url)))
        .unwrap_or_default();
    let byline = match &a.author {
        Some(author) => format!(r#" <span class="by">{}</span>"#, escape(author)),
        None => String::new(),
    };
    let article_url = primary_url.and_then(crate::extraction::web_url);
    let url_row = article_url
        .as_ref()
        .map(|url| {
            let url = escape(url.as_str());
            format!(r#"<p class="article-url"><a id="reader-url" href="{url}">{url}</a></p>"#)
        })
        .unwrap_or_default();
    let video = player.map(|p| p.markup(a.id, visible)).unwrap_or_default();
    let policy = player.map(Player::frame_policy).unwrap_or_default();
    let when = escape(&full_date(a.published_at));
    let link = a
        .url
        .as_deref()
        .map(|u| {
            format!(
                r#"<a class="src" href="{}">{}</a>"#,
                escape(u),
                escape(&a.feed_title)
            )
        })
        .unwrap_or_else(|| escape(&a.feed_title));

    // The stylesheet is local even when the user opts into an external player.
    format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8">
{policy}
<meta name="viewport" content="width=device-width, initial-scale=1">
{base}
<style>
  :root {{ color-scheme: {scheme}; }}
  html {{ -webkit-text-size-adjust: 100%; font-size: 17px; }}
  html, body {{ margin: 0; padding: 0; background: {bg}; color: {fg}; }}
  body {{
    font: 17px/1.65 -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto,
          "Helvetica Neue", system-ui, sans-serif;
    padding: 28px 32px 72px; max-width: 40em; margin: 0 auto;
    overflow-wrap: break-word; word-break: break-word;
  }}
  /* Masthead: source and byline, a rule, then the headline — the order a reader's eye wants,
     and the one NetNewsWire uses. */
  .src {{ color: {accent}; text-decoration: none; font-weight: 600; font-size: 0.87em; }}
  .by {{ color: {muted}; font-size: 0.87em; }}
  .mast {{ margin: 0 0 12px; }}
  .rule {{ border: none; border-top: 1px solid {rule}; margin: 0 0 16px; }}
  h1.t {{ font-size: 1.85em; line-height: 1.2; letter-spacing: -0.012em; margin: 0 0 8px;
          font-weight: 700; }}
  .article-url {{ font-size: 0.87em; line-height: 1.4; margin: 0 0 8px; overflow-wrap: anywhere; }}
  #reader-video {{ margin: 0 0 22px; }}
  #reader-video iframe:not([hidden]) {{ display: block; width: 100%; min-height: 200px; border: 0; }}
  #reader-load-video:not([hidden]) {{ display:block; width:100%; padding:1em; margin-bottom:.4em;
    background:{alt}; color:{accent}; font:inherit; border:1px solid {rule}; border-radius:10px; cursor:pointer; }}
  #reader-watch-video {{ font-size: .87em; }}
  .when {{ color: {muted}; font-size: 0.74em; letter-spacing: 0.06em; text-transform: uppercase;
           margin: 0 0 22px; }}
  a, #reader-load-full {{ color: {accent}; }}
  #reader-load-control {{ position: relative; margin: 28px 0 0; overflow-anchor: none; }}
  #reader-load-error {{ position: absolute; right: 10px; top: 50%; transform: translateY(-50%);
    width: 36px; height: 36px; padding: 7px; border: 0; border-radius: 4px;
    color: inherit; background: transparent; cursor: pointer; }}
  #reader-load-error svg {{ display: block; width: 22px; height: 22px; }}
  #reader-load-error:hover {{ background: color-mix(in srgb, currentColor 10%, transparent); }}
  #reader-load-error:focus-visible {{ outline: 2px solid currentColor; outline-offset: 2px; }}
  #reader-load-control[data-error="true"] .reader-download {{ visibility: hidden; }}
  .reader-sr-only {{ position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden;
    clip-path: inset(50%); white-space: nowrap; }}
  #reader-full-slot {{ overflow-anchor: none; }}
  /* Offered when Load Full Article failed or came back short: the page in the in-app browser,
     where signing in reaches the next load. */
  #reader-browse {{ display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 12px;
    margin: 10px 2px 0; font-size: .85em; color: {muted}; }}
  #reader-browse[hidden] {{ display: none; }}
  #reader-browse-note {{ flex: 1 1 16em; }}
  #reader-browse-link {{ font-weight: 600; text-decoration: none; white-space: nowrap; }}
  #reader-load-full {{ width: 100%; display: flex; align-items: center; gap: 12px;
    padding: 15px 16px; border: 1px solid {rule}; border-radius: 6px;
    background: linear-gradient(color-mix(in srgb, {alt} 80%, {bg}), {alt});
    box-shadow: inset 0 1px 0 color-mix(in srgb, {fg} 8%, transparent), 0 1px 2px #0001;
    font: inherit; cursor: pointer; }}
  .reader-load-label {{ flex: 1; text-align: left; font-size: .85em; font-weight: 600;
    letter-spacing: .015em; text-shadow: 0 1px 0 color-mix(in srgb, {bg} 75%, transparent); }}
  .reader-download {{ width: 21px; height: 21px; flex-shrink: 0; }}
  #reader-load-full[aria-expanded="true"] .reader-download {{ transform: rotate(180deg); }}
  .reader-spinner {{ width: 15px; height: 15px; flex-shrink: 0; border: 2px solid currentColor;
    border-right-color: transparent; border-radius: 50%; display: none; }}
  #reader-load-full[aria-busy="true"] .reader-spinner {{ display: block; animation: reader-spin .85s linear infinite; }}
  #reader-load-full[aria-busy="true"] .reader-download {{ display: none; }}
  @keyframes reader-spin {{ to {{ transform: rotate(360deg); }} }}
  @media (prefers-reduced-motion: reduce) {{ .reader-spinner {{ animation-duration: 2s !important; }} }}
  #reader-load-full:hover:not(:disabled) {{ background: color-mix(in srgb, currentColor 8%, transparent); }}
  #reader-load-full:focus-visible {{ outline: 2px solid currentColor; outline-offset: 3px; }}
  #reader-load-full:disabled {{ opacity: .55; cursor: progress; }}
  #reader-link-tooltip {{ position: fixed; z-index: 2147483647; pointer-events: none;
    max-width: min(680px, calc(100vw - 16px)); padding: 7px 10px;
    background: {alt}; color: {fg}; border: 1px solid {rule}; border-radius: 6px;
    box-shadow: 0 3px 12px #0003; font: 12px/1.4 system-ui, sans-serif;
    overflow-wrap: anywhere; }}
  /* Feed HTML is arbitrary: keep media inside the pane rather than forcing a sideways scroll. */
  img, video, iframe, table {{ max-width: 100%; }}
  img, video {{ height: auto; }}
  table {{ display: block; overflow-x: auto; }}
  iframe {{ border: 0; }}
  figure {{ margin: 1em 0; }}
  pre {{ background: {alt}; padding: 12px; overflow-x: auto; border-radius: 8px; }}
  code {{ font-size: 0.9em; }}
  blockquote {{ margin: 1em 0; padding-left: 1em; border-left: 3px solid {rule}; color: {muted}; }}
  hr {{ border: none; border-top: 1px solid {rule}; }}
  @supports (font: -apple-system-body) {{
    html {{ font: -apple-system-body; }}
  }}
  @media (max-width: 480px) {{
    body {{ padding: 20px 20px 48px; }}
    h1.t {{ font-size: 1.4em; }}
  }}
</style>
<style id="reader-display">{display_style}</style></head>
<body>
<p class="mast">{link}{byline}</p>
<hr class="rule">
<h1 class="t" id="reader-title">{title}</h1>
{url_row}
<p class="when">{when}</p>
{video}
<div id="reader-feed-content">{body}</div>
<div id="reader-full-slot"></div>
<div id="reader-link-tooltip" role="tooltip" hidden></div>
<script>
(() => {{
  const tooltip = document.getElementById('reader-link-tooltip');
  const hide = () => {{ tooltip.hidden = true; tooltip.textContent = ''; }};
  document.addEventListener('pointermove', event => {{
    if (event.pointerType && event.pointerType !== 'mouse' && event.pointerType !== 'pen') {{ hide(); return; }}
    const link = event.target.closest && event.target.closest('a[href]');
    if (!link) {{ hide(); return; }}
    tooltip.textContent = link.href;
    tooltip.hidden = false;
    const box = tooltip.getBoundingClientRect();
    const x = Math.max(8, Math.min(event.clientX + 12, innerWidth - box.width - 8));
    let y = event.clientY + 18;
    if (y + box.height > innerHeight - 8) y = Math.max(8, event.clientY - box.height - 10);
    tooltip.style.left = x + 'px'; tooltip.style.top = y + 'px';
  }});
  document.addEventListener('pointerleave', hide);
  document.addEventListener('scroll', hide, true);
  document.addEventListener('click', hide, true);
  document.addEventListener('keydown', hide);
  window.addEventListener('blur', hide);
}})();
</script>
</body></html>"#,
        display_style = crate::reader_styles::stylesheet(style, dark),
        scheme = if dark { "dark" } else { "light" },
        bg = css(p.bg),
        fg = css(p.text),
        muted = css(p.text_muted),
        accent = css(p.accent),
        alt = css(p.bg_alt),
        rule = css(p.rule),
    )
}

fn css(c: Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (c.r * 255.0).round() as u8,
        (c.g * 255.0).round() as u8,
        (c.b * 255.0).round() as u8
    )
}

/// Escape for HTML text and quoted attributes.
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The pager retains adjacent pages. Native suspension preserves a loaded
/// player. Engines that cannot pause cross-origin video unload the frame.
fn player_lifecycle(
    web: day_piece_webview::WebView,
    view: crate::reader_view::ReaderView,
) -> day_piece_webview::WebView {
    #[cfg(webview_generated_html)]
    let native = day_piece_webview::media_suspension_support() == Support::Native;
    #[cfg(not(webview_generated_html))]
    let native = false;
    if day_core::environment::<crate::reader_pager::PageSlot>().is_some() {
        watch(
            move || (view.visible.get(), view.ready.get()),
            move |&(visible, ready), _| {
                if !ready || (!visible && native) {
                    return;
                }
                let task = day::task(async move {
                    let _ = view
                        .engine
                        .eval(if visible {
                            r#"(() => {
                        const frame = document.querySelector('#reader-video iframe[data-resume]');
                        if (frame) {
                            frame.removeAttribute('data-resume');
                            document.getElementById('reader-load-video').click();
                        }
                    })()"#
                        } else {
                            r#"(() => {
                        const frame = document.querySelector('#reader-video iframe[src]');
                        if (frame) {
                            frame.setAttribute('data-resume', '');
                            frame.removeAttribute('src');
                        }
                    })()"#
                        })
                        .await;
                });
                day::reactive::Scope::current().on_cleanup(move || task.abort());
            },
        );
    }
    #[cfg(webview_generated_html)]
    let web = web.media_suspended(move || !view.visible.get());
    web
}

/// The open article, rendered the way this backend can.
///
/// Where there is a web engine the generated document goes to the web view. A backend
/// without one gets a composed text reader instead of a placeholder leaf.
fn reader_body(
    web: day_piece_webview::WebView,
    has_player: bool,
    page: Signal<String>,
    go: Trigger,
    reload: Trigger,
    view: crate::reader_view::ReaderView,
    document_load: std::rc::Rc<std::cell::RefCell<Option<crate::load_diagnostics::Load>>>,
) -> AnyPiece {
    if day_piece_webview::support() == Support::Unsupported
        || (crate::site_browser::incognito()
            && day_piece_webview::private_browsing_support() == Support::Unsupported)
    {
        article_text().any()
    } else {
        let scene = daynews_core::scene();
        let js = view.engine;
        let web = if has_player {
            player_lifecycle(web, view)
        } else {
            web
        };
        watch(
            || (crate::reader_styles::style(), day::dark_mode()),
            move |_, _| crate::reader_styles::apply_to(js),
        );
        watch(
            move || {
                (
                    view.ready.get(),
                    view.loading.get(),
                    view.active.get(),
                    view.error.get(),
                    view.short.get(),
                    day::locale().get(),
                )
            },
            move |(ready, loading, active, error, short, _), _| {
                if !ready {
                    return;
                }
                let text = if *loading {
                    crate::res::str::reader_view_loading().format()
                } else if *active {
                    crate::res::str::reader_hide_full().format()
                } else {
                    crate::res::str::reader_load_full().format()
                };
                let text = serde_json::to_string(&text).expect(STRING_JSON);
                // Format localized UI text before entering asynchronous web evaluation.
                let failed = error.is_some();
                let message =
                    serde_json::to_string(&if failed { view.status() } else { String::new() })
                        .expect(STRING_JSON);
                // The way out of a paywall or a page extraction cannot read: open it here, where
                // a sign-in lands in the profile the next load reads cookies from.
                let browse = !*loading && (failed || *short) && crate::site_browser::can_browse();
                let note = serde_json::to_string(&if failed {
                    crate::res::str::reader_browse_failed().format()
                } else {
                    crate::res::str::reader_browse_short().format()
                })
                .expect(STRING_JSON);
                let reason = if failed { "'failed'" } else { "'short'" };
                let script = format!(
                    "(() => {{ const button = document.getElementById('reader-load-full'); if (button) {{ button.disabled = {loading}; button.setAttribute('aria-busy', String({loading})); button.setAttribute('aria-expanded', String({active})); button.querySelector('.reader-load-label').textContent = {text}; }} const control = document.getElementById('reader-load-control'); const warning = document.getElementById('reader-load-error'); if (control && warning) {{ control.dataset.error = String({failed}); warning.hidden = !{failed}; warning.title = {message}; document.getElementById('reader-error-status').textContent = {message}; }} const browse = document.getElementById('reader-browse'); if (browse) {{ browse.hidden = !{browse}; browse.dataset.reason = {reason}; document.getElementById('reader-browse-note').textContent = {note}; }} }})()"
                );
                day::task(async move {
                    let _ = js.eval(script).await;
                });
            },
        );
        let profile = scene
            .article
            .with_untracked(|a| a.as_ref().map(|a| crate::site_browser::profile(a.feed_id)))
            .unwrap_or_default();
        crate::reader_menu::article_menu(web, scene, view)
            .profile(profile)
            .js(js)
            .on_load(move || {
                // Resource reloads can retain the previous URL. Verify the rendered
                // document's generation, rather than attributing that URL to an article.
                let pending = document_load.clone();
                let article_load = view.article_load.get_untracked();
                let selected = scene.selected;
                let url = page.get_untracked();
                day::task(async move {
                    let observed = if day_piece_webview::eval_support() == Support::Native {
                        js.eval("document.body.dataset.dayNewsLoadId")
                            .await
                            .ok()
                            .and_then(|value| serde_json::from_str::<String>(&value).ok())
                            .and_then(|value| value.parse::<u64>().ok())
                    } else {
                        // Backends without evaluation can only validate the article URL.
                        let id = url::Url::parse(&url).ok().and_then(|url| {
                            url.query_pairs()
                                .find(|(key, _)| key == "article")
                                .and_then(|(_, id)| id.parse::<u64>().ok())
                        });
                        pending
                            .borrow()
                            .as_ref()
                            .filter(|load| Some(load.article()) == id)
                            .map(|load| load.id())
                    };
                    let mut pending = pending.borrow_mut();
                    if let Some(load) = pending.take_if(|load| {
                        Some(load.id()) == observed
                            && selected.try_get() == Some(Some(load.article()))
                    }) {
                        article_load.finish(load.article(), "loaded");
                        load.finish("loaded", serde_json::json!({}));
                    }
                });
                crate::reader_styles::apply_to(js);
                view.ready.set(true);
                view.show_inline_content(scene);
            })
            .go(go)
            .reload(reload)
            .on_external_link(move |url| {
                // A superseded local document can surface as a cancelled navigation.
                #[cfg(webview_generated_html)]
                if url.starts_with(env!("READER_ORIGIN")) {
                    return day_piece_webview::LinkPolicy::Ignore;
                }
                if !view.visible.get_untracked() {
                    return day_piece_webview::LinkPolicy::Ignore;
                }
                if let Some(id) = url
                    .strip_prefix("day-news-reader://error/")
                    .and_then(|id| id.parse::<u64>().ok())
                {
                    if scene.selected.get_untracked() == Some(id)
                        && view.error.get_untracked().is_some()
                    {
                        let message = view.status();
                        let title = crate::res::str::reader_view_failed().format();
                        let dismiss = crate::res::str::dismiss_alert().format();
                        day::task(async move {
                            alert(title)
                                .message(message)
                                .button(dismiss, ())
                                .present()
                                .await;
                        });
                    }
                    return day_piece_webview::LinkPolicy::Ignore;
                }
                if let Some(id) = url
                    .strip_prefix("day-news-reader://auto/")
                    .and_then(|id| id.parse::<u64>().ok())
                {
                    if scene.selected.get_untracked() == Some(id) {
                        view.auto_load(scene);
                    }
                    return day_piece_webview::LinkPolicy::Ignore;
                }
                if let Some(id) = url
                    .strip_prefix("day-news-reader://load/")
                    .and_then(|id| id.parse::<u64>().ok())
                {
                    if scene.selected.get_untracked() == Some(id) && !view.loading.get_untracked() {
                        view.toggle_from_bar(scene);
                    }
                    return day_piece_webview::LinkPolicy::Ignore;
                }
                let article = scene.article.with_untracked(|a| {
                    a.as_ref()
                        .map(|a| (a.id, a.feed_id, a.url.clone().unwrap_or_default()))
                });
                if let Some(id) = url
                    .strip_prefix("day-news-reader://browse/")
                    .and_then(|id| id.parse::<u64>().ok())
                {
                    // Asked for by the reader to sign in, so it opens here whatever Settings ▸
                    // Browser says about other links.
                    if let Some((article, feed, page)) = article
                        && article == id
                    {
                        crate::site_browser::browse(&page, Some(feed));
                    }
                    return day_piece_webview::LinkPolicy::Ignore;
                }
                // Every other link, the masthead's site name included, opens the way links do,
                // under the article's site profile.
                crate::site_browser::open_link(url, article.map(|(_, feed, _)| feed));
                day_piece_webview::LinkPolicy::Ignore
            })
            .id_of({
                let slot = day_core::environment::<crate::reader_pager::PageSlot>();
                move || {
                    if view.visible.get() {
                        day::id!(reader_web)
                    } else {
                        slot.map_or(day::id!(reader_web), |slot| slot.web_id())
                    }
                }
            })
            .grow(Dimension::Both)
            .any()
    }
}

fn article_text() -> impl Piece {
    let st = daynews_core::scene();
    let view = crate::reader_view::ReaderView::ambient();
    // One label per block, keyed by article and position, so a new article rebuilds the column
    // and a heading keeps its weight instead of reading as one more paragraph.
    let body = move || {
        let Some(a) = view.article(st.article.get()) else {
            return Vec::new();
        };
        let html = a
            .content_html
            .as_deref()
            .or(a.summary.as_deref())
            .unwrap_or_default();
        let mut blocks = crate::format::blocks(html);
        if blocks.is_empty() {
            blocks.push(crate::format::Block {
                text: crate::res::str::reader_no_content().format(),
                heading: false,
            });
        }
        blocks
            .into_iter()
            .enumerate()
            .map(|(i, b)| (format!("{}-{i}", a.id), b))
            .collect::<Vec<_>>()
    };
    let block = |b: crate::format::Block| {
        if b.heading {
            label(b.text)
                .font(Font::Title3)
                .weight(FontWeight::Bold)
                .color(theme::TEXT)
                .a11y(|a| a.role(Role::Heading(2)))
                .any()
        } else {
            label(b.text).color(theme::TEXT).any()
        }
    };
    scroll(
        column((
            label(move || st.article.get().map(|a| a.feed_title).unwrap_or_default())
                .font(Font::Footnote)
                .color(theme::ACCENT),
            label(move || {
                st.article
                    .get()
                    .and_then(|a| a.title)
                    .unwrap_or_else(|| crate::res::str::untitled().format())
            })
            .font(Font::Title2)
            .bold()
            .color(theme::TEXT)
            .a11y(|a| a.role(Role::Heading(1))),
            keyed(
                move || {
                    st.article.with(|a| {
                        let a = a.as_ref()?;
                        let url = crate::extraction::web_url(a.url.as_deref()?)?;
                        Some((a.feed_id, String::from(url)))
                    })
                },
                |(feed, url)| {
                    let feed = *feed;
                    link(url.clone(), url.clone())
                        .font(Font::Footnote)
                        .on_link(move |url| crate::site_browser::open_link(url, Some(feed)))
                        .id(day::id!(reader_url))
                },
            ),
            label(move || {
                st.article
                    .get()
                    .map(|a| full_date(a.published_at))
                    .unwrap_or_default()
            })
            .font(Font::Caption)
            .color(theme::TEXT_MUTED),
            each(
                items(body, |(key, _): &(String, crate::format::Block)| {
                    key.clone()
                }),
                move |slot| block(slot.get().1),
            ),
        ))
        .spacing(10.0)
        .align(HAlign::Leading)
        .padding(Space::XL)
        .grow(Dimension::Width),
    )
    .id(day::id!(reader_text))
    .grow(Dimension::Both)
}

/// The reader pane. Empty state until an article is open.
///
/// The article's commands are declared here (docs/toolbars.md): next-unread, star and mark-read
/// all act on what this pane is showing, so they ride its chrome and leave when it does. The
/// window's bar cannot see the open article, which is why they used to need mirror signals.
pub fn reader_pane() -> AnyPiece {
    if cfg!(any(
        feature = "uikit",
        feature = "material",
        feature = "arkui"
    )) {
        let scene = daynews_core::scene();
        column((
            when(
                move || scene.selected.get().is_none(),
                crate::dashboard::dashboard,
            ),
            when(
                move || scene.selected.get().is_some(),
                crate::reader_pager::reader_pager,
            ),
        ))
        .grow(Dimension::Both)
        .any()
    } else {
        reader_document(true).any()
    }
}

pub(crate) fn reader_document(chrome: bool) -> impl Piece {
    let st = daynews_core::scene();
    let view = crate::reader_view::ReaderView::ambient();
    let player = day::reactive::Memo::new(move || {
        st.article
            .with(|article| crate::extensions::player(article.as_ref()?.url.as_deref()))
    });
    // Both WebView APIs read the same immutable UI-thread-rendered document.
    // Each window owns its document; native IO callbacks never touch UI signals.
    let content = std::sync::Arc::new(std::sync::RwLock::new(std::sync::Arc::<str>::from("")));
    let shared = content.clone();
    let provider = ResourceProvider::new(move |request| {
        if request.path == "reader.html" {
            ResourceResponse::new(
                "text/html; charset=utf-8",
                shared.read().unwrap_or_else(|e| e.into_inner()).as_bytes(),
            )
        } else {
            ResourceResponse::not_found()
        }
    });
    let document_url = provider.url("reader.html");
    let page = Signal::new(document_url.clone());
    let go = Trigger::new();
    let reload = Trigger::new();
    #[cfg(webview_generated_html)]
    let generated = content.clone();
    let rendered = std::rc::Rc::new(std::cell::RefCell::new(None));
    let document_load = std::rc::Rc::new(std::cell::RefCell::new(
        None::<crate::load_diagnostics::Load>,
    ));
    let pending_document = document_load.clone();
    let cleanup_document = document_load.clone();
    day::reactive::Scope::current().on_cleanup(move || {
        cleanup_document.borrow_mut().take();
    });
    // Re-render only for article/locale changes. Typography and colors update the live
    // document through its dedicated stylesheet, preserving reading position.
    bind(
        move || {
            (
                st.article
                    .with(|a| a.as_ref().map(|a| (a.id, a.url.clone()))),
                player.get(),
                view.active.get(),
                view.extracted.get(),
                day::locale().get(),
                crate::site_browser::incognito(),
                st.article.with(|a| {
                    a.as_ref()
                        .map(|a| crate::reader_options::options(Some(a.feed_id)))
                }),
            )
        },
        move |(_, player, ..)| {
            let original = st.article.get_untracked();
            // A different article is a navigation, not a reload of the previous document:
            // web engines restore the old scroll offset when reloading the same URL.
            let next_page = original
                .as_ref()
                .map(|a| format!("{document_url}?article={}", a.id))
                .unwrap_or_else(|| document_url.clone());
            let inline = original
                .as_ref()
                .is_some_and(|a| crate::reader_options::options(Some(a.feed_id)).inline);
            let key = original.as_ref().map(|a| {
                (
                    a.id,
                    a.url.clone(),
                    day::locale().get_untracked(),
                    inline,
                    crate::site_browser::incognito(),
                    player.clone(),
                )
            });
            if inline && *rendered.borrow() == key && view.ready.get_untracked() {
                view.show_inline_content(st);
                return;
            }
            *rendered.borrow_mut() = key;
            view.ready.set(false);
            // Full-article extraction may redirect. Its URL resolves the extracted HTML;
            // the article header always identifies the link the feed supplied.
            let primary_url = original.as_ref().and_then(|a| a.url.clone());
            let article = if inline {
                original
            } else {
                view.article(original)
            };
            let load = article.as_ref().map(|a| {
                crate::load_diagnostics::Load::start(
                    "reader_document",
                    a.id,
                    if !inline && view.active.get_untracked() {
                        "reader_view"
                    } else {
                        "feed_content"
                    },
                )
            });
            let mut doc = article
                .as_ref()
                .map(|a| {
                    document(
                        a,
                        primary_url.as_deref(),
                        !inline && view.active.get_untracked(),
                        player.as_ref(),
                        view.visible.get_untracked(),
                    )
                })
                .unwrap_or_default();
            if let Some(load) = &load {
                doc = doc.replacen(
                    "<body>",
                    &format!("<body data-day-news-load-id=\"{}\">", load.id()),
                    1,
                );
                load.event(
                    "html_ready",
                    serde_json::json!({"document_bytes": doc.len()}),
                );
                view.article_load.get_untracked().event(
                    load.article(),
                    "html_ready",
                    serde_json::json!({"document_bytes": doc.len()}),
                );
            }
            *pending_document.borrow_mut() = load;
            *content.write().unwrap_or_else(|e| e.into_inner()) = doc.into();
            if (day_piece_webview::support() == Support::Unsupported
                || (crate::site_browser::incognito()
                    && day_piece_webview::private_browsing_support() == Support::Unsupported))
                && let Some(load) = pending_document.borrow_mut().take()
            {
                view.article_load
                    .get_untracked()
                    .finish(load.article(), "text_prepared");
                load.finish("text_prepared", serde_json::json!({}));
            }
            // Generated HTML snapshots are replaced with go. A reload would
            // restore the old snapshot when extraction changes the same item.
            if page.get_untracked() != next_page
                || player.as_ref().is_some_and(Player::native_origin)
            {
                page.set(next_page);
                go.notify();
            } else {
                reload.notify();
            }
        },
    );

    column((
        when(
            move || st.article.get().is_none(),
            move || {
                if chrome {
                    // The overview owns a native scroll view. On AppKit, start it at the top
                    // for each new sidebar scope; live updates within a scope keep its offset.
                    #[cfg(feature = "appkit")]
                    {
                        switch(move || st.scope.get(), |_| crate::dashboard::dashboard()).any()
                    }
                    #[cfg(not(feature = "appkit"))]
                    crate::dashboard::dashboard().any()
                } else {
                    let load = day_core::environment::<crate::reader_pager::PageSlot>()
                        .expect("only the pager builds a chrome-less document, inside its PageSlot")
                        .1;
                    column((
                        when(
                            move || load.get() == crate::reader_pager::PageLoad::Loading,
                            spinner,
                        ),
                        label(move || match load.get() {
                            crate::reader_pager::PageLoad::Loading => {
                                crate::res::str::reader_page_loading().format()
                            }
                            crate::reader_pager::PageLoad::Unavailable => {
                                crate::res::str::reader_page_unavailable().format()
                            }
                            crate::reader_pager::PageLoad::Failed => {
                                crate::res::str::reader_page_failed().format()
                            }
                        }),
                    ))
                    .spacing(Space::M)
                    .grow(Dimension::Both)
                    .any()
                }
            },
        ),
        when(
            move || st.article.get().is_some(),
            move || {
                let provider = provider.clone();
                #[cfg(webview_generated_html)]
                let generated = generated.clone();
                let document_load = document_load.clone();
                keyed(
                    move || {
                        st.article.with(|article| {
                            article.as_ref().map(|article| {
                                (
                                    // Each article gets its own AppKit scroll view, including
                                    // when returning to an article in the same feed. Read and
                                    // star changes keep the current view and its position.
                                    #[cfg(feature = "appkit")]
                                    article.id,
                                    crate::site_browser::profile(article.feed_id).storage_key(),
                                    player.get(),
                                    crate::settings::BROWSER.get(),
                                    day::locale().get(),
                                )
                            })
                        })
                    },
                    move |_| {
                        let player = player.get();
                        let resources = || {
                            web_view_resources(provider.clone(), "reader.html").url_binding(page)
                        };
                        #[cfg(webview_generated_html)]
                        let web = if let Some(video) = player.as_ref().filter(|p| p.native_origin())
                        {
                            let html = generated.clone();
                            let Ok(web) = day_piece_webview::web_view_html_shared(
                                move || html.read().unwrap_or_else(|e| e.into_inner()).clone(),
                                env!("READER_ORIGIN"),
                            )
                            .and_then(|web| {
                                web.allowed_frame_origins(video.origins().iter().copied())
                            }) else {
                                return article_text().any();
                            };
                            web
                        } else {
                            resources()
                        };
                        #[cfg(not(webview_generated_html))]
                        let web = resources();
                        reader_body(
                            web,
                            player.as_ref().is_some_and(Player::inline),
                            page,
                            go,
                            reload,
                            view,
                            document_load.clone(),
                        )
                    },
                )
            },
        ),
    ))
    .background(theme::BG)
    .grow(Dimension::Both)
    // The commands follow the open article: a new one re-derives the list with its own starred
    // and read state, and no article at all contributes nothing, so the bar carries them only
    // while there is something to act on (https://daybrite.dev/docs/reference/toolbars).
    .toolbar(move || match st.article.get().filter(|_| chrome) {
        Some(a) => crate::toolbar::article_items(a),
        None => Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn document_escapes_metadata_and_resolves_publication_links() {
        // Synthetic publication data, not app-owned UI strings.
        let mut article = daynews_core::StoredArticle {
            id: 1,
            feed_id: 1,
            feed_title: "Fixture & source".into(),
            title: Some("<Fixture title>".into()),
            url: Some("https://fixture.example/posts/story?x=1&y=2".into()),
            author: Some("<Fixture author>".into()),
            published_at: 0,
            summary: None,
            content_html: Some(r#"<p><img src="../image.png"></p>"#.into()),
            is_read: false,
            is_starred: false,
        };
        let html = super::document_in_appearance(&article, false);
        assert!(html.contains("&lt;Fixture title&gt;"));
        assert!(html.contains("&lt;Fixture author&gt;"));
        assert!(html.contains(r#"<base href="https://fixture.example/posts/story?x=1&amp;y=2">"#));
        assert!(html.contains(r#"<img src="../image.png">"#));
        let (_, after_title) = html.split_once("</h1>").unwrap();
        let (links, _) = after_title.split_once(r#"<p class="when">"#).unwrap();
        let url = "https://fixture.example/posts/story?x=1&amp;y=2";
        assert!(links.contains(&format!(r#"<a id="reader-url" href="{url}">{url}</a>"#)));
        assert_eq!(links.matches("<a ").count(), 1);
        // An extracted document can have a different base while its header keeps the feed URL.
        let redirected = super::document_with_style(
            &article,
            Some("https://fixture.example/original"),
            None,
            true,
            false,
            &crate::reader_styles::ReaderStyle::default(),
        );
        assert!(redirected.contains(r#"id="reader-url" href="https://fixture.example/original""#));
        assert!(
            redirected.contains(r#"<base href="https://fixture.example/posts/story?x=1&amp;y=2">"#)
        );
        assert!(!html.contains(r#"<div id="reader-video">"#));
        article.url = Some("https://www.youtube.com/watch?v=abc123_-XYZ".into());
        let html = super::document_in_appearance(&article, false);
        assert_eq!(
            html.contains(r#"id="reader-load-video""#),
            crate::extensions::inline_available()
        );
        assert!(!html.contains(" src=\"https://"));
        let original_url = article.url.clone();
        let player = crate::extensions::player(original_url.as_deref());
        article.url = Some("https://fixture.example/redirected".into());
        let redirected = super::document_with_style(
            &article,
            original_url.as_deref(),
            player.as_ref(),
            true,
            false,
            &crate::reader_styles::ReaderStyle::default(),
        );
        assert!(redirected.contains(r#"<base href="https://fixture.example/redirected">"#));
        assert!(
            redirected
                .contains(r#"id="reader-url" href="https://www.youtube.com/watch?v=abc123_-XYZ""#)
        );
        assert!(redirected.contains(r#"id="reader-watch-video""#));
        assert!(html.contains(r#"id="reader-watch-video" href="day-news-reader://browse/1""#));
        for absent in [None, Some("file:///fixture/private".into())] {
            article.url = absent;
            assert!(!super::document_in_appearance(&article, true).contains(r#"id="reader-url""#));
        }
    }
}
