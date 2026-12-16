// SPDX-License-Identifier: GPL-2.0-or-later
//! Statically linked reader extensions. Matching is synchronous and receives no
//! browser, credentials, network client, publisher markup or database handle.
use url::Url;

pub struct ArticleContext<'a> {
    /// The link from the original item, even after full-text extraction redirects.
    pub primary_url: &'a Url,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Video {
    pub embed_url: Url,
    /// Exact HTTPS origins, including any destinations of frame redirects.
    pub frame_origins: &'static [&'static str],
    pub aspect_ratio: (u16, u16),
}

impl Video {
    fn valid(&self) -> bool {
        let url = &self.embed_url;
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && self.aspect_ratio.0 > 0
            && self.aspect_ratio.1 > 0
            && self
                .frame_origins
                .contains(&url.origin().ascii_serialization().as_str())
            && self.frame_origins.iter().all(|origin| {
                !origin.contains(['*', ';', ',', '"', '\''])
                    && Url::parse(origin).is_ok_and(|u| {
                        u.scheme() == "https" && u.origin().ascii_serialization() == *origin
                    })
            })
    }
}

pub trait ReaderExtension: Sync {
    fn id(&self) -> &'static str;
    fn video(&self, article: &ArticleContext<'_>) -> Option<Video>;
}

/// Registration order determines precedence. A disabled or invalid match
/// cannot prevent another extension or the ordinary reader from taking over.
pub struct Registry(pub &'static [&'static dyn ReaderExtension]);

impl Registry {
    pub fn video(
        &self,
        article: &ArticleContext<'_>,
        enabled: impl Fn(&str) -> bool,
    ) -> Option<(&'static str, Video)> {
        self.0
            .iter()
            .filter(|ext| enabled(ext.id()))
            .find_map(|ext| {
                let video = ext.video(article)?;
                video.valid().then_some((ext.id(), video))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(&'static str, &'static str);
    impl ReaderExtension for Fixture {
        fn id(&self) -> &'static str {
            self.0
        }
        fn video(&self, _: &ArticleContext<'_>) -> Option<Video> {
            Some(Video {
                embed_url: self.1.parse().unwrap(),
                frame_origins: &["https://video.example"],
                aspect_ratio: (16, 9),
            })
        }
    }
    #[test]
    fn only_the_first_enabled_safe_match_wins() {
        let registry = Registry(&[
            &Fixture("wrong-host", "https://video.example.invalid/"),
            &Fixture("credentials", "https://user@video.example/"),
            &Fixture("plain", "http://video.example/"),
            &Fixture("first", "https://video.example/1"),
            &Fixture("second", "https://video.example/2"),
        ]);
        let article = ArticleContext {
            primary_url: &"https://example.org".parse().unwrap(),
        };
        assert_eq!(registry.video(&article, |_| true).unwrap().0, "first");
        assert_eq!(
            registry.video(&article, |id| id != "first").unwrap().0,
            "second"
        );
        assert!(registry.video(&article, |_| false).is_none());
    }
    #[test]
    fn an_invalid_extra_origin_invalidates_the_whole_policy() {
        let mut video = Video {
            embed_url: "https://video.example/1".parse().unwrap(),
            frame_origins: &["https://video.example", "https://other.example/path"],
            aspect_ratio: (16, 9),
        };
        assert!(!video.valid());
        video.frame_origins = &["https://video.example", "https://*.example"];
        assert!(!video.valid());
        video.frame_origins = &["https://video.example", "*"];
        assert!(!video.valid());
        video.frame_origins = &["https://video.example"];
        assert!(video.valid());
        video.aspect_ratio.1 = 0;
        assert!(!video.valid());
    }
}
