// SPDX-License-Identifier: MPL-2.0
//! Compatibility copy of the account rows from day-piece-webdav-settings.
//! Remove when the published dependency advertises account_section.
use super::*;
use daynews_db::webdav::day_sync_webdav::webdav as day_webdav;

fn account_field(name: day::LocalizedText, control: impl Piece) -> impl Piece {
    if day::size_class().is_some_and(|c| c.width == WidthClass::Compact) {
        let accessible_name = name.clone();
        column((
            label(name).font(Font::Footnote).secondary(),
            control
                .a11y(move |a| a.label(accessible_name))
                .grow(Dimension::Width),
        ))
        .align(HAlign::Leading)
        .spacing(Space::XS)
        .grow(Dimension::Width)
        .any()
    } else {
        labeled(name, control).any()
    }
}

/// A saved account retains the user's choice of where the service URL ends.
pub struct AccountFields {
    pub endpoint: String,
    pub saved_folder: Option<String>,
    pub default_folder: &'static str,
    pub username: String,
}

const SERVERS: &[&str] = &[
    "https://myfiles.fastmail.com/",
    "https://app.koofr.net/dav/Koofr/",
    "https://webdav.pcloud.com/",
    "https://ewebdav.pcloud.com/",
];

fn folder_path(folder: &str) -> Result<day_webdav::ResourcePath, day_webdav::Error> {
    if folder.is_empty() {
        return Ok(day_webdav::ResourcePath::root());
    }
    day_webdav::ResourcePath::from_segments(folder.split('/'), true)
}

fn target(server: &str, folder: &str) -> Result<String, day_webdav::Error> {
    Ok(day_webdav::Endpoint::loopback(server)?.url(&folder_path(folder)?))
}

impl AccountFields {
    fn address(&self) -> (String, String) {
        if self.endpoint.is_empty() {
            return (String::new(), self.default_folder.into());
        }
        let folder = self.saved_folder.as_deref().unwrap_or(self.default_folder);
        if !folder.is_empty()
            && let Ok(path) = folder_path(folder)
            && let Some(base) = self.endpoint.strip_suffix(path.as_encoded_str())
            && base.ends_with('/')
            && target(base, folder).ok().as_ref() == Some(&self.endpoint)
        {
            return (base.into(), folder.into());
        }
        (self.endpoint.clone(), String::new())
    }
}

fn server_input(
    url: Signal<String>,
    locked: impl Fn() -> bool + Copy + 'static,
    label: day::LocalizedText,
) -> impl Piece {
    if cfg!(target_os = "ios") {
        let choices = SERVERS
            .iter()
            .map(|&s| menu_item(s).action(move || url.set(s.into())))
            .collect::<Vec<_>>();
        row((
            text_field(url)
                .input_purpose(InputPurpose::Url)
                .read_only(locked)
                .id(day::id!(dav_endpoint))
                .grow(Dimension::Width),
            menu_button(label, choices)
                .icon(Symbol::Down)
                .icon_only()
                .enabled(move || !locked())
                .id(day::id!(dav_servers)),
        ))
        .grow(Dimension::Width)
        .any()
    } else {
        let servers = Signal::new(SERVERS.iter().map(|s| (*s).to_owned()).collect());
        day::combobox::combo_box(servers, url)
            .enabled(move || !locked())
            .id(day::id!(dav_endpoint))
            .grow(Dimension::Width)
            .any()
    }
}

#[derive(Clone, Copy)]
struct Draft {
    url: Signal<String>,
    folder: Signal<String>,
    username: Signal<String>,
    password: Signal<String>,
    invalid: Signal<bool>,
}
impl Draft {
    fn new(account: AccountFields) -> Self {
        let (base, folder) = account.address();
        Self {
            url: Signal::new(base),
            folder: Signal::new(folder),
            username: Signal::new(account.username),
            password: Signal::new(String::new()),
            invalid: Signal::new(false),
        }
    }
    fn ready(self, busy: bool, can_reuse_password: bool) -> bool {
        !busy
            && (!self.password.get().is_empty() || can_reuse_password)
            && !self.username.get().trim().is_empty()
            && !self.url.get().trim().is_empty()
    }
    fn save(
        self,
        busy: bool,
        saved_password: impl FnOnce(&str, &str) -> Option<String>,
        submit: impl FnOnce(String, String, String, String),
    ) {
        if busy {
            return;
        }
        let folder = self.folder.get_untracked().trim().to_owned();
        let Ok(endpoint) = target(self.url.get_untracked().trim(), &folder) else {
            self.invalid.set(true);
            return;
        };
        self.invalid.set(false);
        let username = self.username.get_untracked().trim().to_owned();
        let mut password = self.password.get_untracked();
        if password.is_empty() {
            let Some(saved) = saved_password(&endpoint, &username).filter(|s| !s.is_empty()) else {
                return;
            };
            password = saved;
        }
        self.password.set_if_changed(password.clone());
        submit(endpoint, folder, username, password);
    }
    fn refresh(self, new: &((String, String), String), old: Option<&((String, String), String)>) {
        if Some(new) == old {
            return;
        }
        let ((base, folder), username) = new;
        self.url.set_if_changed(base.clone());
        self.folder.set_if_changed(folder.clone());
        self.username.set_if_changed(username.clone());
        self.password.set_if_changed(String::new());
        self.invalid.set_if_changed(false);
    }
}
/// One native settings section with independent rows. The vector preserves the host API.
/// A blank password reuses the saved credential only for the same endpoint and username.
/// Saved credentials remain visible as masked dots. The caller verifies edits before saving.
pub fn account_sections(
    account: impl Fn() -> AccountFields + Copy + 'static,
    saved_password: impl Fn() -> String + Copy + 'static,
    configured: impl Fn() -> bool + Copy + 'static,
    busy: impl Fn() -> bool + Copy + 'static,
    labels: SectionLabels,
    submit: impl Fn(String, String, String, String) + Copy + 'static,
) -> Vec<Section> {
    let SectionLabels {
        server_section,
        account_section,
        help,
        fields: labels,
    } = labels;
    let draft = Draft::new(account());
    let password_mounted = Signal::new(false);
    let Draft {
        url,
        folder,
        username,
        password,
        invalid,
    } = draft;
    watch(
        move || {
            let saved = account();
            (saved.address(), saved.username)
        },
        move |new, old| {
            draft.refresh(new, old);
            if Some(new) != old && password_mounted.get_untracked() {
                draft.password.set_if_changed(saved_password());
            }
        },
    );
    let same_account = move |endpoint: &str, username: &str| {
        let saved = account();
        configured() && saved.endpoint == endpoint && saved.username == username
    };
    let valid = move || {
        draft.ready(
            busy(),
            configured() && account().username == username.get().trim(),
        )
    };
    let save = move || {
        draft.save(
            busy(),
            |endpoint, username| same_account(endpoint, username).then(saved_password),
            submit,
        )
    };
    let draft_owner = day::reactive::Scope::current();
    let endpoint_label = labels.endpoint.clone();
    let section = Section::new()
        .row(rows::custom(move || {
            let title = server_section.clone();
            let message = help.clone();
            row((
                label(account_section.clone()).font(Font::Headline),
                spacer(),
                button(title.clone())
                    .icon(Symbol::Info)
                    .icon_only()
                    .plain()
                    .id(day::id!(dav_info))
                    .action(move || {
                        let info = alert(title.clone())
                            .message(message.clone())
                            .button(day::res::str::day_ok(), ());
                        day::task(async move {
                            info.present().await;
                        });
                    }),
            ))
            .align(VAlign::Center)
            .grow(Dimension::Width)
        }))
        .row(rows::custom(move || {
            account_field(
                endpoint_label.clone(),
                server_input(url, move || configured() || busy(), endpoint_label.clone()),
            )
        }))
        .row(rows::custom(move || {
            account_field(
                labels.folder.clone(),
                text_field(folder)
                    .input_purpose(InputPurpose::Url)
                    .read_only(move || configured() || busy())
                    .id(day::id!(dav_folder))
                    .grow(Dimension::Width),
            )
        }))
        .row(rows::custom(move || {
            account_field(
                labels.username.clone(),
                text_field(username)
                    .input_purpose(InputPurpose::Username)
                    .read_only(busy)
                    .id(day::id!(dav_username))
                    .grow(Dimension::Width),
            )
        }))
        .row(rows::custom(move || {
            if password.get_untracked().is_empty() {
                password.set_if_changed(saved_password());
            }
            password_mounted.set(true);
            day::reactive::Scope::current().on_cleanup(move || {
                if draft_owner.is_alive() {
                    password_mounted.set(false);
                    password.set_if_changed(String::new());
                }
            });
            account_field(
                labels.password.clone(),
                secure_field(password)
                    .read_only(busy)
                    .submit_label(SubmitLabel::Go)
                    .on_submit(move || {
                        if valid() {
                            save();
                        }
                    })
                    .id(day::id!(dav_password))
                    .grow(Dimension::Width),
            )
        }))
        .row(
            rows::action(
                move || {
                    if configured() {
                        labels.update.format()
                    } else {
                        labels.connect.format()
                    }
                },
                save,
            )
            .enabled(valid)
            .id(day::id!(dav_connect)),
        )
        .footer(move || {
            if invalid.get() {
                labels.invalid_address.format()
            } else {
                String::new()
            }
        });
    vec![section]
}
