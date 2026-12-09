// SPDX-License-Identifier: GPL-2.0-or-later
//! Fleet Reader state. Native platforms use an asynchronous database actor; the web build
//! retains its OPFS transport until transferable worker jobs are available there.
#[cfg(not(target_arch = "wasm32"))]
pub mod activity;
pub mod badge;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
#[cfg(any(target_arch = "wasm32", test))]
#[allow(dead_code, unused_imports)]
mod legacy;
#[cfg(target_arch = "wasm32")]
pub use legacy::*;

/// The library's file name in the app's data directory ([`store_dir`]).
pub const LIBRARY: &str = "library.db";

// Error diagnostics are data. The application supplies a localized presentation on the UI.
#[derive(Clone, Copy)]
pub struct StorageError(pub day_reactive::Signal<Option<String>>);
impl day_core::Ambient for StorageError {
    fn create() -> Self {
        Self(day_reactive::Signal::new(None))
    }
}
fn report(error: day_persistence::DbError) {
    use day_core::Ambient;
    StorageError::app().0.set(Some(error.to_string()));
}

/// Only the selected article identities affect the vocabulary. Changes to polling metadata
/// or to read marks outside All Unread can leave a count in progress.
fn cloud_members(
    data: day_reactive::Signal<Option<daynews_db::dashboard::Dashboard>>,
) -> day_reactive::Memo<Option<std::sync::Arc<[i64]>>> {
    day_reactive::Memo::new(move || {
        data.with(|snapshot| snapshot.as_ref().map(|d| d.article_ids.clone()))
    })
}

type CloudKey = (std::sync::Arc<[i64]>, String);
