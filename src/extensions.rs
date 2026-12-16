// SPDX-License-Identifier: GPL-2.0-or-later
//! Fleet Reader owns settings, localization and rendering. Providers only
//! receive a parsed article URL.
use crate::{reader::escape, res, settings};
use daynews_extensions::{ArticleContext, Registry, Video};

static EXTENSIONS: Registry = Registry(&[&daynews_ext_youtube::YouTube]);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Player {
    video: Video,
    provider: &'static str,
    automatic: bool,
    inline: bool,
}

pub(crate) fn player(primary: Option<&str>) -> Option<Player> {
    let url = crate::extraction::web_url(primary?)?;
    resolve(&url, inline_available())
}

/// Web builds serve the resource document from the browser's own HTTP(S)
/// site. Other hosts need the WebView API that assigns a native web origin.
pub fn inline_available() -> bool {
    #[cfg(webview_generated_html)]
    if day_piece_webview::html_support() == day_spec::Support::Native {
        return true;
    }
    cfg!(all(feature = "dom", target_arch = "wasm32"))
}

fn resolve(url: &url::Url, inline: bool) -> Option<Player> {
    let article = ArticleContext { primary_url: url };
    let (provider, video) = EXTENSIONS.video(&article, |id| match id {
        daynews_ext_youtube::ID => settings::YOUTUBE.get(),
        _ => false,
    })?;
    let automatic = match provider {
        daynews_ext_youtube::ID => settings::YOUTUBE_AUTO.get(),
        _ => false,
    } && !crate::site_browser::incognito();
    Some(Player {
        video,
        provider,
        automatic,
        inline,
    })
}

impl Player {
    pub fn inline(&self) -> bool {
        self.inline
    }

    pub fn native_origin(&self) -> bool {
        self.inline && !cfg!(target_arch = "wasm32")
    }

    #[cfg(webview_generated_html)]
    pub fn origins(&self) -> &'static [&'static str] {
        self.video.frame_origins
    }

    /// The browser resource document gets the same policy as native HTML.
    pub fn frame_policy(&self) -> String {
        if !self.inline || self.native_origin() {
            return String::new();
        }
        format!(
            r#"<meta http-equiv="Content-Security-Policy" content="frame-src {}">"#,
            escape(&self.video.frame_origins.join(" "))
        )
    }

    pub fn markup(&self, article: u64, visible: bool) -> String {
        let (player, watch) = match self.provider {
            daynews_ext_youtube::ID => (
                res::str::reader_youtube_player(),
                res::str::reader_watch_on_youtube(),
            ),
            _ => return String::new(),
        };
        let title = escape(&player.format());
        let watch = escape(&watch.format());
        let link = format!(
            r#"<a id="reader-watch-video" href="day-news-reader://browse/{article}">{watch}</a>"#
        );
        if !self.inline {
            return format!(r#"<div id="reader-video">{link}</div>"#);
        }
        let load = escape(&res::str::reader_load_player().format());
        let src = escape(self.video.embed_url.as_str());
        let (width, height) = self.video.aspect_ratio;
        // A deferred iframe has no src, even on engines that ignore loading=lazy.
        // Only the active article may start an automatic connection.
        let (button, frame) = match (self.automatic, visible) {
            (true, true) => (" hidden", format!(r#"src="{src}""#)),
            (true, false) => ("", "hidden data-resume".to_owned()),
            (false, _) => ("", "hidden".to_owned()),
        };
        format!(
            r#"<div id="reader-video">
<button id="reader-load-video" type="button"{button} onclick="const f=this.nextElementSibling; f.src=f.dataset.src; f.hidden=false; this.hidden=true">{load}</button>
<iframe title="{title}" data-src="{src}" {frame} style="aspect-ratio:{width}/{height}" referrerpolicy="strict-origin-when-cross-origin" allow="encrypted-media; picture-in-picture; fullscreen" allowfullscreen></iframe>
{link}</div>"#
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_and_automatic_players_respect_visibility_and_privacy() {
        let url = "https://youtu.be/abc123_-XYZ".parse().unwrap();
        let html = |visible| resolve(&url, true).unwrap().markup(42, visible);
        assert!(!html(true).contains(" src="));
        assert!(html(true).contains("https://www.youtube-nocookie.com/embed/abc123_-XYZ"));
        assert!(!html(true).contains("fleet-reader.app"));
        settings::YOUTUBE_AUTO.set(true);
        assert!(html(true).contains(" src="));
        assert!(!html(false).contains(" src="));
        assert!(html(false).contains("data-resume"));
        settings::INCOGNITO.set(true);
        assert!(!html(true).contains(" src="));
        settings::INCOGNITO.set(false);
        settings::YOUTUBE_AUTO.set(false);
        settings::YOUTUBE.set(false);
        assert!(resolve(&url, true).is_none());
        settings::YOUTUBE.set(true);
        let fallback = resolve(&url, false).unwrap();
        let html = fallback.markup(42, true);
        assert!(html.contains("day-news-reader://browse/42"));
        assert!(!html.contains("<iframe"));
        assert!(!html.contains("fleet-reader.app"));
    }

    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    #[test]
    fn extension_preferences_survive_restart() {
        const STEP: &str = "FLEET_TEST_EXTENSION_STEP";
        if let Ok(step) = std::env::var(STEP) {
            let expected = step == "read";
            assert_eq!(settings::YOUTUBE.get_untracked(), !expected);
            assert_eq!(settings::YOUTUBE_AUTO.get_untracked(), expected);
            if !expected {
                settings::YOUTUBE_AUTO.set(true);
                settings::YOUTUBE.set(false);
                day::reactive::flush_sync();
            }
            return;
        }
        let store = crate::test_prefs::PreferenceTest::new(settings::YOUTUBE.key());
        for step in ["write", "read"] {
            let status = store
                .child("extensions::tests::extension_preferences_survive_restart")
                .env(STEP, step)
                .status()
                .unwrap();
            assert!(status.success());
        }
    }
}
