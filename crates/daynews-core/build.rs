// SPDX-License-Identifier: GPL-2.0-or-later
fn main() {
    // Published day-sync 0.3.6 only exposes transport operations and checkpoints.
    println!("cargo::rustc-check-cfg=cfg(sync_progress_api)");
    println!("cargo::rerun-if-env-changed=DEP_DAY_SYNC_PROGRESS_API");
    if std::env::var("DEP_DAY_SYNC_PROGRESS_API").as_deref() == Ok("1") {
        println!("cargo::rustc-cfg=sync_progress_api");
    }
}
