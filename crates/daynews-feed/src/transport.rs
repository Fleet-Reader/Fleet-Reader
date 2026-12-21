// SPDX-License-Identifier: GPL-2.0-or-later
//! Feed GETs only. Never apply HTTP fallback to accounts, WebDAV, or article browsing.
use crate::{CacheValidators, HttpError, discovery::web_url};
use day_part_http::{Cache, Client, Cookies, Redirects, Request, Response};
use std::{sync::OnceLock, time::Duration};
use url::{Host, Url};

const LIMIT: usize = 16 * 1024 * 1024;

fn client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .cookies(Cookies::Off)
            .cache(Cache::Off)
            .redirects(if day_part_http::capabilities().manual_redirects {
                Redirects::Never
            } else {
                // Keep native redirect following on browser-managed transports.
                Redirects::default()
            })
            .build()
    })
}

// Local test servers and on-device publishers may speak HTTP on a single port.
fn upgrade(url: &Url) -> Option<Url> {
    if url.scheme() != "http"
        || match url.host()? {
            Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
            Host::Ipv4(ip) => ip.is_loopback(),
            Host::Ipv6(ip) => ip.is_loopback(),
        }
    {
        return None;
    }
    let mut secure = url.clone();
    secure.set_scheme("https").ok()?;
    Some(secure)
}

/// An HTTP publisher may have no TLS listener or publish feeds only on the old path.
/// DNS failures, cancellation, access controls and rate limits never trigger a downgrade.
fn unavailable(response: &Result<Response, HttpError>) -> bool {
    match response {
        Err(HttpError::Connect | HttpError::Timeout | HttpError::Tls(_) | HttpError::Io(_)) => true,
        Ok(r) => matches!(r.status, 404 | 410) && r.header("retry-after").is_none(),
        _ => false,
    }
}

pub(super) async fn get(
    url: &str,
    accept: &str,
    validators: &CacheValidators,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<Response, HttpError> {
    let request = |url: &str, budget: Duration| {
        Request::get(url)
            .header("Accept", accept)
            .header("User-Agent", crate::USER_AGENT)
            .conditional(validators)
            .timeout(Duration::from_secs(25).min(budget))
            .timeout_total(budget)
    };
    let Some(target) = web_url(url) else {
        // Bundled web demo feeds use browser-relative paths.
        #[cfg(target_arch = "wasm32")]
        if url::Url::parse(url).is_err() && !url.starts_with("//") {
            return day_part_http::fetch_limited_with_progress_future(
                request(url, Duration::from_secs(30)),
                LIMIT,
                progress,
            )
            .await;
        }
        return Err(HttpError::BadUrl("feed URL".into()));
    };
    // Browser and ArkWeb transports own their redirects. On native transports
    // inspect each Location before any plaintext connection is made.
    let client = client();
    follow(
        target,
        client.capabilities().manual_redirects,
        async |url, timeout| {
            client
                .fetch_limited_with_progress_future(request(url, timeout), LIMIT, &mut progress)
                .await
        },
    )
    .await
}

async fn follow(
    mut target: Url,
    manual: bool,
    mut send: impl AsyncFnMut(&str, Duration) -> Result<Response, HttpError>,
) -> Result<Response, HttpError> {
    let deadline = daynews_time::now_epoch_ms().saturating_add(30_000);
    let remaining = || {
        let ms = deadline.saturating_sub(daynews_time::now_epoch_ms());
        if ms == 0 {
            Err(HttpError::Timeout)
        } else {
            Ok(Duration::from_millis(ms))
        }
    };
    let mut previous = None;
    for _ in 0..=10 {
        // A secure endpoint may explicitly redirect back to its HTTP equivalent.
        let probe = upgrade(&target).filter(|secure| previous.as_ref() != Some(secure));
        let mut response = if let Some(secure) = probe {
            let attempt = send(secure.as_str(), remaining()?.min(Duration::from_secs(8))).await;
            if unavailable(&attempt) {
                send(target.as_str(), remaining()?).await?
            } else {
                target = secure;
                attempt?
            }
        } else {
            send(target.as_str(), remaining()?).await?
        };
        if response.url.is_empty() {
            response.url = target.to_string();
        }
        if manual
            && matches!(response.status, 301 | 302 | 303 | 307 | 308)
            && let Some(location) = response.header("location")
        {
            let next = target
                .join(location)
                .ok()
                .and_then(|to| web_url(to.as_str()))
                .ok_or_else(|| HttpError::BadUrl("feed redirect".into()))?;
            previous = Some(target);
            target = next;
        } else {
            return Ok(response);
        }
    }
    Err(HttpError::TooManyRedirects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    type Reply = Result<Response, HttpError>;

    fn redirect(to: &str) -> Response {
        Response::new(302, vec![("location".into(), to.into())], vec![])
    }
    fn response(status: u16) -> Response {
        Response::new(status, vec![], vec![])
    }

    // All synthetic replies are immediately ready. Check every requested URL, including
    // scheme, explicit port, path and query, so accidental HTTP requests fail the test.
    fn run<const N: usize>(url: &str, steps: [(&str, Reply); N]) -> Reply {
        let mut steps = steps.into_iter();
        let poll = std::pin::pin!(follow(web_url(url).unwrap(), true, async |url, budget| {
            let (expected, result) = steps.next().expect("unexpected publisher request");
            assert_eq!(url, expected);
            assert!(budget <= Duration::from_secs(30));
            result
        },))
        .poll(&mut Context::from_waker(Waker::noop()));
        let Poll::Ready(result) = poll else {
            panic!("fixture blocked")
        };
        assert_eq!(steps.len(), 0);
        result
    }

    #[test]
    fn upgrades_http_at_entry_and_each_redirect_without_changing_subscription_identity() {
        let original = "http://news.invalid/rss?source=one";
        let mut feed = response(200);
        feed.body = br#"<rss version="2.0"><channel><title>Test</title><link>https://news.invalid/</link><description>Test</description><item><title>A</title><link>story</link></item></channel></rss>"#.to_vec();
        let expected = crate::parse(&feed.body, original).unwrap();
        let r = run(
            original,
            [
                (
                    "https://news.invalid/rss?source=one",
                    Ok(redirect("http://other.invalid:8080/daily/rss")),
                ),
                (
                    "https://other.invalid:8080/daily/rss",
                    Ok(redirect("latest")),
                ),
                ("https://other.invalid:8080/daily/latest", Ok(feed)),
            ],
        )
        .unwrap();
        let crate::FeedUpdate::Modified(parsed, ..) =
            crate::process_response(r, original, &CacheValidators::default(), None).unwrap()
        else {
            panic!()
        };
        assert_eq!(parsed.items[0].guid, expected.items[0].guid);
        assert_eq!(parsed.items[0].url, expected.items[0].url);
    }

    #[test]
    fn only_a_failed_http_upgrade_can_fall_back() {
        let plain = "http://news.invalid/rss";
        let secure = "https://news.invalid/rss";
        for outcome in [
            Err(HttpError::Connect),
            Err(HttpError::Tls(String::new())),
            Err(HttpError::Timeout),
            Ok(response(404)),
            Ok(redirect(plain)),
        ] {
            let r = run(plain, [(secure, outcome), (plain, Ok(response(200)))]).unwrap();
            assert_eq!(r.url, plain);
        }
        let r = run(secure, [(secure, Err(HttpError::Tls("fixture".into())))]);
        assert!(matches!(r, Err(HttpError::Tls(_))));
        for e in [
            HttpError::Dns,
            HttpError::Cancelled,
            HttpError::BodyTooLarge { limit: 1 },
        ] {
            assert_eq!(run(plain, [(secure, Err(e.clone()))]).unwrap_err(), e);
        }
        for status in [304, 401, 403, 429, 503] {
            assert_eq!(
                run(plain, [(secure, Ok(response(status)))]).unwrap().status,
                status
            );
        }
    }

    #[test]
    fn redirects_cannot_escape_web_urls_or_loop_unboundedly() {
        let start = "https://feed.invalid/";
        for to in ["file:///tmp/fixture", "https://user:password@feed.invalid/"] {
            assert!(matches!(
                run(start, [(start, Ok(redirect(to)))]),
                Err(HttpError::BadUrl(_))
            ));
        }
        assert!(matches!(
            run(
                start,
                std::array::from_fn::<_, 11, _>(|_| (start, Ok(redirect("/"))))
            ),
            Err(HttpError::TooManyRedirects)
        ));
    }
}
