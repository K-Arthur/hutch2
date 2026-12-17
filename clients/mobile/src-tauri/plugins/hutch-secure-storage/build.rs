//! Expose the native Android project to Tauri's Gradle generation.
//!
//! `tauri-build` in the app crate collects `DEP_<LINKS>_ANDROID_LIBRARY_PATH`
//! from every dependency with a Cargo `links` key and writes
//! `tauri.settings.gradle` from it, so the generated Android project keeps this
//! module across `cargo tauri android init`.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=android");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    println!(
        "cargo:android_library_path={}",
        manifest.join("android").display()
    );
}
