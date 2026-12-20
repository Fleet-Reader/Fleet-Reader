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
    println!("cargo::rustc-check-cfg=cfg(shared_activity_actions)");
    println!("cargo::rerun-if-env-changed=DEP_DAY_PIECE_WEBDAV_SETTINGS_ACTIVITY_ACTIONS");
    if std::env::var("DEP_DAY_PIECE_WEBDAV_SETTINGS_ACTIVITY_ACTIONS").as_deref() == Ok("1") {
        println!("cargo::rustc-cfg=shared_activity_actions");
    }
    println!("cargo::rustc-check-cfg=cfg(shared_account_section)");
    println!("cargo::rerun-if-env-changed=DEP_DAY_PIECE_WEBDAV_SETTINGS_ACCOUNT_SECTION");
    if std::env::var("DEP_DAY_PIECE_WEBDAV_SETTINGS_ACCOUNT_SECTION").as_deref() == Ok("1") {
        println!("cargo::rustc-cfg=shared_account_section");
    }
    // WebView 0.6 has no Cargo links metadata. Use the application's resolved
    // version so a development build with 0.7 can exercise native HTML while
    // the release lock continues to build with the published resource API.
    println!("cargo::rustc-check-cfg=cfg(webview_generated_html)");
    println!("cargo::rerun-if-changed=Cargo.lock");
    let lock = std::fs::read_to_string("Cargo.lock").expect("Fleet Reader workspace lock");
    let lock = lock.parse::<toml::Table>().expect("valid Cargo.lock");
    let packages = lock["package"].as_array().expect("locked packages");
    if packages.iter().any(|p| {
        p["name"].as_str() == Some("day-piece-webview")
            && p["version"]
                .as_str()
                .and_then(|v| semver::Version::parse(v).ok())
                .is_some_and(|v| v >= semver::Version::new(0, 7, 0))
    }) {
        println!("cargo::rustc-cfg=webview_generated_html");
        println!("cargo::rerun-if-changed=Day.toml");
        let manifest = std::fs::read_to_string("Day.toml").expect("Day manifest");
        let manifest = manifest.parse::<toml::Table>().expect("valid Day.toml");
        let id = manifest["app"]["id"].as_str().expect("Fleet Reader app ID");
        println!(
            "cargo::rustc-env=READER_ORIGIN=https://{}/",
            id.to_ascii_lowercase()
        );
    }
    day_build::prebuild_project().expect("day-build: prebuild");
}
