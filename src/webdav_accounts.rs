// SPDX-License-Identifier: GPL-2.0-or-later
//! The native Settings group for Fleet Reader’s WebDAV account.
use crate::res;
use day::prelude::*;
use day_piece_settings::{Group, Section, rows};
use day_piece_webdav_settings::{AccountFields, Labels, SectionLabels};
use daynews_core::webdav::{self, Phase};

#[cfg(not(shared_webdav_activity))]
static SYNC_INTERVAL: day_piece_settings::prelude::Pref<u32> =
    day_piece_settings::prelude::Pref::new(webdav::INTERVAL_KEY, || {
        webdav::DEFAULT_INTERVAL_MINUTES
    });

fn interval_row() -> day_piece_settings::Row {
    let title = res::str::dav_sync_interval();
    let minutes = |value: u32| res::str::dav_sync_interval_minutes(value as f64);
    #[cfg(shared_webdav_activity)]
    let row = day_piece_webdav_settings::activity::interval_row(title, minutes);
    #[cfg(not(shared_webdav_activity))]
    let row = rows::choice(
        &SYNC_INTERVAL,
        title,
        webdav::INTERVAL_CHOICES.map(|n| (n, minutes(n))),
    );
    row.id(day::id!(dav_sync_interval))
}

pub fn group() -> Group {
    // Keep the existing route for bookmarks and scripts. Sections are constructed in the
    // preferences page’s scope, so its password draft is released when the user leaves.
    Group::new("accounts", res::str::dav_settings_title())
        .icon(res::vectors::manage_accounts)
        .sections_with(|| day::reactive::untrack(sections))
}

fn sections() -> Vec<Section> {
    let status = webdav::status();
    let configured = move || status.with(|s| !s.space_id.is_empty());
    let busy = move || {
        status.with(|s| {
            matches!(
                s.phase,
                Phase::Working | Phase::Restart | Phase::DisconnectRestart
            )
        })
    };
    let current = status.get_untracked();
    let reqwest = Signal::new(current.reqwest);
    let space_id = Signal::new(current.space_id);
    watch(
        move || status.with(|s| (s.space_id.clone(), s.reqwest)),
        move |(id, mode), _| {
            space_id.set_if_changed(id.clone());
            reqwest.set_if_changed(*mode);
        },
    );
    let mut sections = vec![Section::new().row(rows::custom(move || {
        column((
            label(move || match status.get().phase {
                Phase::Disabled => res::str::dav_disabled().format(),
                Phase::Working => res::str::sync_working().format(),
                Phase::Ready => res::str::sync_ready().format(),
                Phase::Restart => res::str::dav_restart().format(),
                Phase::Failed => res::str::dav_failed().format(),
                Phase::Attention => res::str::dav_attention().format(),
                Phase::ReadOnly => res::str::dav_read_only().format(),
                Phase::Paused => res::str::dav_paused().format(),
                Phase::DisconnectRestart => res::str::dav_disconnect_restart().format(),
            })
            .id(day::id!(dav_status)),
            day_piece_webdav_settings::failure_details(res::str::dav_more_info(), move || {
                let s = status.get();
                if !matches!(s.phase, Phase::Failed | Phase::Attention) {
                    return None;
                }
                s.detail
                    .map(|detail| res::str::dav_diagnostic(detail).format())
            }),
        ))
        .align(HAlign::Leading)
        .grow(Dimension::Width)
    }))];
    sections.push(
        Section::new()
            .row(interval_row())
            .row(
                rows::action(res::str::sync_now(), webdav::sync_now)
                    .enabled(move || {
                        status.with(|s| {
                            matches!(s.phase, Phase::Ready | Phase::Failed | Phase::Attention)
                        })
                    })
                    .id(day::id!(dav_sync_now)),
            )
            .row(crate::activity::button_row()),
    );
    sections.extend(day_piece_webdav_settings::account_sections(
        move || {
            status.with(|s| AccountFields {
                endpoint: s.endpoint.clone(),
                saved_folder: s.folder.clone(),
                default_folder: "Fleet-Reader",
                username: s.username.clone(),
            })
        },
        move || status.with_untracked(|s| webdav::password_for_settings(&s.endpoint, &s.username)),
        configured,
        busy,
        SectionLabels {
            server_section: res::str::dav_server_section(),
            account_section: res::str::dav_account_section(),
            help: res::str::dav_description(),
            fields: Labels {
                endpoint: res::str::dav_endpoint(),
                folder: res::str::dav_app_folder(),
                invalid_address: res::str::dav_invalid_address(),
                username: res::str::dav_username(),
                password: res::str::dav_password(),
                connect: res::str::dav_connect(),
                update: res::str::dav_update_credentials(),
            },
        },
        move |url, folder, username, password| {
            if configured() {
                webdav::update_credentials(username, password, reqwest.get_untracked());
            } else {
                let space = space_id.get_untracked().trim().to_owned();
                webdav::prepare(
                    url,
                    folder,
                    username,
                    password,
                    reqwest.get_untracked(),
                    (!space.is_empty()).then_some(space),
                );
            }
        },
    ));
    sections.push(Section::new().row(rows::custom(move || advanced(space_id, reqwest))));
    sections
}

fn advanced(space_id: Signal<String>, reqwest: Signal<bool>) -> impl Piece {
    let status = webdav::status();
    let configured = move || status.with(|s| !s.space_id.is_empty());
    let busy = move || {
        status.with(|s| {
            matches!(
                s.phase,
                Phase::Working | Phase::Restart | Phase::DisconnectRestart
            )
        })
    };
    let advanced = Signal::new(false);
    column((
        button(res::str::dav_advanced())
            .plain()
            .icon(move || {
                if advanced.get() {
                    Symbol::Down
                } else {
                    Symbol::Forward
                }
            })
            .action(move || advanced.set(!advanced.get_untracked()))
            .id(day::id!(dav_advanced))
            .grow(Dimension::Width),
        when(
            move || advanced.get(),
            move || {
                column((
                    form((section((
                        labeled(
                            res::str::dav_space_id(),
                            text_field(space_id)
                                .read_only(configured)
                                .id(day::id!(dav_space_id))
                                .grow(Dimension::Width),
                        ),
                        labeled(
                            res::str::dav_reqwest(),
                            toggle(reqwest).id(day::id!(dav_reqwest)),
                        ),
                    ))
                    .footer(res::str::dav_advanced_help()),))
                    .grow(Dimension::Width),
                    when(configured, move || {
                        column((
                            button(res::str::dav_copy_space())
                                .bordered()
                                .action(move || {
                                    let _ =
                                        day::clipboard::set_text(&status.get_untracked().space_id);
                                })
                                .id(day::id!(dav_copy_space))
                                .grow(Dimension::Width),
                            button(move || {
                                if status.get().phase == Phase::Paused {
                                    res::str::dav_resume().format()
                                } else {
                                    res::str::dav_pause().format()
                                }
                            })
                            .bordered()
                            .enabled(move || {
                                matches!(
                                    status.get().phase,
                                    Phase::Ready | Phase::Failed | Phase::Attention | Phase::Paused
                                )
                            })
                            .action(move || {
                                webdav::pause(status.get_untracked().phase != Phase::Paused)
                            })
                            .id(day::id!(dav_pause))
                            .grow(Dimension::Width),
                            label(move || {
                                res::str::sync_pending(status.get().pending as f64).format()
                            })
                            .font(Font::Footnote)
                            .id(day::id!(dav_pending)),
                            button(res::str::dav_disconnect())
                                .bordered()
                                .enabled(move || !busy())
                                .action(|| {
                                    let dialog = alert(res::str::dav_disconnect())
                                        .message(res::str::dav_disconnect_message())
                                        .destructive(res::str::dav_disconnect_confirm(), ())
                                        .cancel(res::str::sync_cancel());
                                    day::task(async move {
                                        if dialog.present().await.is_some() {
                                            webdav::disconnect();
                                        }
                                    });
                                })
                                .id(day::id!(dav_disconnect))
                                .grow(Dimension::Width),
                        ))
                        .spacing(Space::M)
                        .align(HAlign::Leading)
                        .grow(Dimension::Width)
                    }),
                ))
                .spacing(Space::M)
                .align(HAlign::Leading)
                .grow(Dimension::Width)
            },
        ),
    ))
    .spacing(Space::M)
    .align(HAlign::Leading)
    .grow(Dimension::Width)
}
