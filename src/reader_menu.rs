// SPDX-License-Identifier: GPL-2.0-or-later
//! Commands for the link or image under an article's context menu.
use crate::{reader_view::ReaderView, res, site_browser};
use day::prelude::*;
use day_piece_webview::{
    DownloadEvent, DownloadRequest, DownloadResponder, WebMenuAction, WebMenuItem, WebMenuTarget,
    WebView,
};
use daynews_core::NewsScene;

const OPEN_LINK: &str = "open-link";
const OPEN_IMAGE: &str = "open-image";

#[derive(Clone, Copy)]
enum ImageDestination {
    External,
    Window,
    Cover,
}

impl ImageDestination {
    fn current() -> Self {
        if !site_browser::can_browse() || !crate::settings::BROWSER.get_untracked().is_empty() {
            Self::External
        } else if day_core::capability(day_spec::Cap::MultiWindow) == Support::Native {
            Self::Window
        } else {
            Self::Cover
        }
    }
}

pub(crate) fn article_menu(web: WebView, scene: NewsScene, view: ReaderView) -> WebView {
    let owner = site_browser::Browser::ambient();
    let destination = ImageDestination::current();
    let image = match destination {
        ImageDestination::External => res::str::reader_menu_image_browser(),
        ImageDestination::Window => res::str::reader_menu_image_window(),
        ImageDestination::Cover => res::str::reader_menu_image(),
    };
    let entries = [
        WebMenuItem::new(
            OPEN_LINK,
            res::str::reader_menu_link_browser().format(),
            WebMenuTarget::Link,
        )
        .browser_on_web(),
        WebMenuItem::new(OPEN_IMAGE, image.format(), WebMenuTarget::Image).browser_on_web(),
        WebMenuItem::new(
            "download-image",
            res::str::reader_menu_download_image().format(),
            WebMenuTarget::DownloadImage,
        ),
    ];
    web.web_context_menu(entries, move |action| {
        let Some((article, feed)) = scene
            .article
            .with_untracked(|a| a.as_ref().map(|a| (a.id, a.feed_id)))
        else {
            return;
        };
        if !view.visible.get_untracked() || scene.selected.get_untracked() != Some(article) {
            return;
        }
        dispatch(action, article, |url| match destination {
            ImageDestination::External => crate::settings::open_link(&url),
            ImageDestination::Cover => owner.show(url, Some(feed)),
            ImageDestination::Window => {
                let profile = site_browser::profile(feed);
                day::open_window(crate::window(), move || {
                    day_piece_webview::web_view(Signal::new(url))
                        .profile(profile)
                        .on_external_link(|_| day_piece_webview::LinkPolicy::InView)
                        .grow(Dimension::Both)
                });
            }
        });
    })
    .on_download(save_image)
}

fn dispatch(action: &WebMenuAction, article: u64, open_image: impl FnOnce(String)) {
    if source_article(&action.document) != Some(article)
        || crate::extraction::web_url(&action.url).is_none()
    {
        return;
    }
    match action.id.as_str() {
        // This explicit command always uses the system browser, even for in-app browsing.
        OPEN_LINK => open_url(&action.url),
        OPEN_IMAGE => open_image(action.url.clone()),
        _ => {}
    }
}

fn source_article(document: &str) -> Option<u64> {
    url::Url::parse(document)
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == "article")?
        .1
        .parse()
        .ok()
}

fn save_image(request: DownloadRequest, reply: DownloadResponder) {
    let name = request.suggested_name;
    toast(res::str::reader_menu_download_started(name.clone()));
    #[cfg(target_os = "ios")]
    stage_image_for_export(request.id, name, reply);
    #[cfg(not(target_os = "ios"))]
    {
        let display_name = name.clone();
        reply.save_to_downloads(&name, move |event| match event {
            DownloadEvent::Finished { .. } => {
                toast(res::str::reader_menu_download_saved(display_name.clone()))
            }
            DownloadEvent::Failed(_) => toast(res::str::reader_menu_download_failed()),
            DownloadEvent::Progress { .. } => {}
        });
    }
}

#[cfg(target_os = "ios")]
fn stage_image_for_export(id: u64, name: String, reply: DownloadResponder) {
    use day_spec::present::{PresentResult, PresentSpec};

    let directory = std::env::temp_dir().join(format!("fleet-image-{}-{id}", std::process::id()));
    if std::fs::create_dir(&directory).is_err() {
        toast(res::str::reader_menu_download_failed());
        reply.cancel();
        return;
    }
    let file = directory.join(&name);
    reply.save_to(file.clone(), move |event| match event {
        DownloadEvent::Finished { .. } => {
            let directory = directory.clone();
            let file = file.clone();
            let name = name.clone();
            let export = PresentSpec::SaveFile {
                title: res::str::reader_menu_download_image().format(),
                suggested_name: name.clone(),
                src_path: file.to_string_lossy().into_owned(),
                filters: Vec::new(),
            };
            day::task(async move {
                let result = day_core::present(export).await;
                let _ = std::fs::remove_file(file);
                let _ = std::fs::remove_dir(directory);
                if matches!(result, PresentResult::Files(ref files) if !files.is_empty()) {
                    toast(res::str::reader_menu_download_saved(name));
                }
            });
        }
        DownloadEvent::Failed(_) => {
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_dir(&directory);
            toast(res::str::reader_menu_download_failed());
        }
        DownloadEvent::Progress { .. } => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use day_core::conformance::{opened_urls, set_intercepting_urls};

    #[test]
    fn only_current_article_links_open_the_system_browser() {
        // Synthetic reader document and linked image.
        let mut action = WebMenuAction {
            id: OPEN_LINK.into(),
            document: "https://reader.example/reader.html?article=7".into(),
            url: "https://publisher.example/story?q=a%26b#section".into(),
        };
        set_intercepting_urls(true);
        dispatch(&action, 7, |_| panic!("link opened in the image viewer"));
        dispatch(&action, 8, |_| panic!("stale document"));
        let link = action.url.clone();
        action.url = "javascript:alert(1)".into();
        dispatch(&action, 7, |_| panic!("non-web URL"));
        action.id = OPEN_IMAGE.into();
        action.url = "https://publisher.example/photo.jpg".into();
        let mut image = None;
        dispatch(&action, 7, |url| image = Some(url));
        let opened = opened_urls();
        set_intercepting_urls(false);
        assert_eq!(opened, [link]);
        assert_eq!(image, Some(action.url));
    }
}
