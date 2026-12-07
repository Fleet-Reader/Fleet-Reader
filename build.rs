// SPDX-License-Identifier: GPL-2.0-or-later
//! Generates typed resource constants from this app's `resource/` directory (§18.5).
//!
//! `day-build` scans `resource/{images,assets,fonts}` and writes `$OUT_DIR/day_resources.rs`, which
//! `src/lib.rs` surfaces as the `res` module. App code then references bundled resources by a
//! compiler-checked symbol, `image(res::images::app_logo)`, instead of a bare string: a typo is
//! a build error, the resource is guaranteed bundled, and the available names autocomplete.
//! Adding or removing a file under `resource/` regenerates on the next build.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(shared_webdav_activity)");
    println!("cargo::rerun-if-env-changed=DEP_DAY_PIECE_WEBDAV_SETTINGS_ACTIVITY_API");
    if std::env::var("DEP_DAY_PIECE_WEBDAV_SETTINGS_ACTIVITY_API").as_deref() == Ok("2") {
        println!("cargo::rustc-cfg=shared_webdav_activity");
    }
    day_build::prebuild_project().expect("day-build: prebuild");
}
