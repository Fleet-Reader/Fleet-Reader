// SPDX-License-Identifier: MPL-2.0
//! Presentation shared by the WebDAV activity log and its host applications.
use day::prelude::*;
use day_piece_settings::{Row, rows};
use std::rc::Rc;

const WINDOW: &str = "webdav.activity";
const MOBILE: bool = cfg!(any(
    target_os = "ios",
    target_os = "android",
    target_env = "ohos"
));

/// A settings button opening a reusable desktop window or a native mobile sheet.
/// The mobile builder receives the sheet binding so its Done button can dismiss it.
pub fn button_row<P: Piece>(
    title: day::LocalizedText,
    build: impl Fn(Option<Signal<bool>>) -> P + 'static,
) -> Row {
    let build = Rc::new(build);
    if MOBILE {
        rows::custom(move || {
            let presented = Signal::new(false);
            let build = build.clone();
            column((
                button(title.clone())
                    .action(move || presented.set(true))
                    .id(day::id!(dav_activity)),
                cover(presented, move |_| build(Some(presented)))
                    .large_sheet()
                    .unrouted(),
            ))
            .align(HAlign::Leading)
        })
    } else {
        rows::action(title.clone(), move || {
            let build = build.clone();
            day::open_window(
                day::WindowOptions::default()
                    .key(WINDOW)
                    .title(title.format())
                    .size(660.0, 520.0)
                    .min_size(360.0, 280.0)
                    .remember_frame(WINDOW),
                move || build(None),
            );
        })
        .id(day::id!(dav_activity))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Info,
    Success,
    Warning,
    Error,
}
impl Level {
    fn tint(self) -> Ink {
        match self {
            Self::Info => SystemColor::Accent,
            Self::Success => SystemColor::Success,
            Self::Warning => SystemColor::Warning,
            Self::Error => SystemColor::Destructive,
        }
        .into()
    }
    fn needs_attention(self) -> bool {
        matches!(self, Self::Warning | Self::Error)
    }
}

#[derive(Clone, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub level: Level,
    pub headline: String,
    pub context: String,
    pub detail: String,
}
pub struct Labels {
    pub title: day::LocalizedText,
    pub done: day::LocalizedText,
    pub details: day::LocalizedText,
    pub errors: day::LocalizedText,
    pub copy: day::LocalizedText,
    pub load_failed: day::LocalizedText,
    pub no_errors: day::LocalizedText,
    pub empty: day::LocalizedText,
}

/// Detail navigation is local to the mobile sheet.
#[derive(Clone, PartialEq)]
struct Detail(i64);
#[derive(Clone)]
struct DetailTitle(day::LocalizedText);
impl Route for Detail {
    fn key(&self) -> String {
        format!("activity-entry-{}", self.0)
    }
    fn title(&self) -> String {
        day::reactive::Scope::current()
            .use_context::<DetailTitle>()
            .map(|t| t.0.format())
            .unwrap_or_default()
    }
    fn from_key(key: &str) -> Option<Self> {
        key.strip_prefix("activity-entry-")?.parse().ok().map(Self)
    }
}

fn details(entry: &Entry) -> impl Piece + use<> {
    column((
        label(entry.headline.clone()).font(Font::Headline),
        label(entry.context.clone()).secondary().selectable(),
        label(entry.detail.clone())
            .selectable()
            .id(day::id!(activity_detail)),
    ))
    .spacing(Space::XS)
    .align(HAlign::Leading)
    .padding(Space::M)
    .grow(Dimension::Width)
}

/// Show newest-first entries in a recycling native list. Desktop selection updates the
/// detail pane. On a phone the same selection pushes a detail page with native back navigation.
pub fn log_with_actions(
    entries: impl Fn() -> Vec<Entry> + 'static,
    loaded: Signal<bool>,
    failed: Signal<bool>,
    labels: Labels,
    sheet: Option<Signal<bool>>,
    actions: impl Piece,
) -> impl Piece {
    let all = Memo::new(entries);
    let errors = Signal::new(false);
    let visible = Memo::new(move || {
        all.with(|rows| {
            rows.iter()
                .filter(|e| !errors.get() || e.level.needs_attention())
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let selected = Signal::new(None::<i64>);
    let path = Signal::new(Vec::<Detail>::new());
    let selected_entry = Memo::new(move || {
        let id = selected.get()?;
        visible.with(|rows| rows.iter().find(|e| e.id == id).cloned())
    });
    watch(
        move || selected_entry.get().is_some(),
        move |exists, _| {
            if !exists {
                selected.set_if_changed(None);
                path.set_if_changed(Vec::new());
            }
        },
    );
    let controls = row((
        labeled(labels.errors, toggle(errors).id(day::id!(activity_errors))),
        spacer(),
        button(labels.copy)
            .id(day::id!(activity_copy))
            .enabled(move || visible.with(|rows| !rows.is_empty()))
            .action(move || {
                let content = visible.with(|rows| {
                    rows.iter()
                        .map(|e| {
                            [e.headline.as_str(), e.context.as_str(), e.detail.as_str()]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .collect::<Vec<_>>()
                        .join("\n\n")
                });
                let _ = day::clipboard::set_text(&content);
            }),
    ))
    .spacing(Space::S)
    .padding(Space::M);
    let rows = list(items(move || visible.get(), |e: &Entry| e.id), |slot| {
        list_item(move || slot.field(|e| e.headline.clone()))
            .subtitle(move || slot.field(|e| e.context.clone()))
            .symbol(crate::res::vectors::circle_fill.symbol())
            .icon_tint(move || slot.field(|e| e.level.tint()))
    })
    .on_select(move |id| {
        selected.set(Some(id));
        if sheet.is_some() {
            path.set(vec![Detail(id)]);
        }
    })
    .selected_rows(move || {
        selected
            .get()
            .and_then(|id| visible.with(|rows| rows.iter().position(|e| e.id == id)))
            .into_iter()
            .collect()
    })
    .row_height(RowHeight::Uniform(52.0))
    .separators()
    .empty(move || {
        let empty = labels.empty.clone();
        let no_errors = labels.no_errors.clone();
        label(move || {
            if loaded.get() && !failed.get() {
                if errors.get() {
                    no_errors.format()
                } else {
                    empty.format()
                }
            } else {
                String::new()
            }
        })
        .secondary()
    })
    .id(day::id!(activity_list))
    .grow(Dimension::Both);
    let list_page = column((
        controls,
        actions,
        divider(),
        when(
            move || failed.get(),
            move || label(labels.load_failed.clone()),
        ),
        rows,
    ))
    .grow(Dimension::Both);
    if let Some(sheet) = sheet {
        day::reactive::Scope::current().provide(DetailTitle(labels.details));
        nav_stack(path, list_page)
            .title(labels.title)
            .toolbar(
                toolbar_button(day::id!(activity_done), labels.done)
                    .action(move || sheet.set(false))
                    .placement(ToolbarPlacement::Primary),
            )
            .destination(move |route: &Detail| {
                let id = route.0;
                scroll(switch(
                    move || visible.with(|rows| rows.iter().find(|e| e.id == id).cloned()),
                    |entry| entry.as_ref().map(details).any(),
                ))
                .grow(Dimension::Both)
            })
            .any()
    } else {
        column((
            list_page,
            switch(
                move || selected_entry.get(),
                |e| {
                    e.as_ref()
                        .map(|entry| {
                            column((divider(), scroll(details(entry)).max_height(148.0)))
                                .grow(Dimension::Width)
                        })
                        .any()
                },
            ),
        ))
        .grow(Dimension::Both)
        .any()
    }
}
