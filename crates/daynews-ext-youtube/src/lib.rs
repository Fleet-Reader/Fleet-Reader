// SPDX-License-Identifier: GPL-2.0-or-later
//! Individual videos linked by YouTube Atom items. Never forward publisher
//! markup, tracking parameters, playlists or arbitrary URLs to a player.
use daynews_extensions::{ArticleContext, ReaderExtension, Video};
use url::Url;

pub struct YouTube;
pub const ID: &str = "youtube";

impl ReaderExtension for YouTube {
    fn id(&self) -> &'static str {
        ID
    }

    fn video(&self, article: &ArticleContext<'_>) -> Option<Video> {
        let id = video_id(article.primary_url)?;
        let url = format!("https://www.youtube-nocookie.com/embed/{id}?playsinline=1");
        Some(Video {
            embed_url: Url::parse(&url).ok()?,
            frame_origins: &["https://www.youtube-nocookie.com"],
            aspect_ratio: (16, 9),
        })
    }
}

fn video_id(url: &Url) -> Option<String> {
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let mut path = url.path_segments()?;
    let route = (url.host_str()?, path.next()?, path.next());
    if path.next().is_some() {
        return None;
    }
    let id = match route {
        ("youtube.com" | "www.youtube.com" | "m.youtube.com", "watch", None) => {
            let mut ids = url.query_pairs().filter(|(key, _)| key == "v");
            let id = ids.next()?.1;
            if ids.next().is_some() {
                return None;
            }
            id
        }
        (
            "youtube.com" | "www.youtube.com" | "m.youtube.com",
            "shorts" | "live" | "embed",
            Some(id),
        )
        | ("www.youtube-nocookie.com", "embed", Some(id))
        | ("youtu.be", id, None) => id.into(),
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')))
    .then(|| id.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use daynews_extensions::Registry;
    fn resolve(url: &str) -> Option<Video> {
        let registry = Registry(&[&YouTube]);
        registry
            .video(
                &ArticleContext {
                    primary_url: &url.parse().unwrap(),
                },
                |_| true,
            )
            .map(|(_, v)| v)
    }
    #[test]
    fn all_routes_embed_only_the_video_id() {
        for source in [
            "https://www.youtube.com/watch?v=abc123_-XYZ&list=fixture",
            "https://youtube.com/watch?time=42&v=abc123_-XYZ",
            "https://youtu.be/abc123_-XYZ?t=30",
            "https://m.youtube.com/shorts/abc123_-XYZ",
            "https://www.youtube.com/live/abc123_-XYZ",
            "https://www.youtube.com/embed/abc123_-XYZ",
            "https://www.youtube-nocookie.com/embed/abc123_-XYZ",
        ] {
            let video = resolve(source).unwrap();
            assert_eq!(
                video.embed_url.as_str(),
                "https://www.youtube-nocookie.com/embed/abc123_-XYZ?playsinline=1"
            );
            assert_eq!(video.frame_origins, ["https://www.youtube-nocookie.com"]);
        }
    }
    #[test]
    fn unrelated_and_ambiguous_links_stay_ordinary_articles() {
        for source in [
            "https://www.youtube.com/channel/abc123_-XYZ",
            "https://www.youtube.com/watch?v=invalid",
            "https://www.youtube.com/watch?v=abc123_-XYZ&v=def123_-XYZ",
            "https://youtube.com.example/watch?v=abc123_-XYZ",
            "https://youtu.be/abc123_-XYZ/extra",
            "https://youtu.be:8443/abc123_-XYZ",
            "https://user@youtu.be/abc123_-XYZ",
            "ftp://youtu.be/abc123_-XYZ",
            "https://youtube.com/watch?v=abc123_-XY%22",
            "https://youtube.com/watch?v=abc123_-XY%2F",
            "https://youtube.com/playlist?list=abc123_-XYZ",
        ] {
            assert!(resolve(source).is_none(), "{source}");
        }
    }
}
