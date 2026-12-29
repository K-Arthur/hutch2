//! Selects the real-engine test tier.
//!
//! The media integration tests that render real output need the exact
//! operator-supplied FFmpeg/FFprobe build pinned in `upstream.lock.json`
//! (its SHA-256 hashes are the maintainer's own system build; it is not
//! redistributed by Hutch). On a machine that has that build we emit
//! `cfg(pinned_engine)` so those tests run by default. On a bare runner
//! (for example CI's distribution FFmpeg) the cfg is absent and the
//! tests compile to `#[ignore]` with a reason instead of failing the
//! hash pin. The runtime check in `src/pin.rs` is the real security gate;
//! this only chooses which test tier runs.

#[cfg(target_os = "linux")]
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(pinned_engine)");
    println!("cargo:rerun-if-env-changed=HUTCH_FFMPEG_BIN");
    println!("cargo:rerun-if-env-changed=HUTCH_FFPROBE_BIN");
    println!("cargo:rerun-if-env-changed=PATH");
    println!("cargo:rerun-if-changed=upstream.lock.json");
    detect_pinned_engine();
}

#[cfg(target_os = "linux")]
fn detect_pinned_engine() {
    let Some(ffmpeg) = resolve_tool("HUTCH_FFMPEG_BIN", "ffmpeg") else {
        return;
    };
    let Some(ffprobe) = resolve_tool("HUTCH_FFPROBE_BIN", "ffprobe") else {
        return;
    };
    let Some(tag) = pinned_tag() else {
        return;
    };
    let ffmpeg_matches = version_line(&ffmpeg).is_some_and(|line| line.contains(tag.as_str()));
    let ffprobe_matches = version_line(&ffprobe).is_some_and(|line| line.contains(tag.as_str()));
    if ffmpeg_matches && ffprobe_matches {
        println!("cargo::rustc-cfg=pinned_engine");
    }
}

#[cfg(not(target_os = "linux"))]
fn detect_pinned_engine() {}

#[cfg(target_os = "linux")]
fn resolve_tool(env_var: &str, name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(env_var) {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    which(name)
}

#[cfg(target_os = "linux")]
fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn version_line(tool: &PathBuf) -> Option<String> {
    let output = Command::new(tool).arg("-version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().next().map(str::to_owned)
}

#[cfg(target_os = "linux")]
fn pinned_tag() -> Option<String> {
    let lock = std::fs::read_to_string("upstream.lock.json").ok()?;
    let upstreams = lock.find("\"upstreams\"")?;
    let ffmpeg_offset = lock[upstreams..].find("\"ffmpeg\"")?;
    let region = &lock[upstreams + ffmpeg_offset..];
    let tag_key = region.find("\"tag\"")?;
    let tail = &region[tag_key..];
    let colon = tail.find(':')?;
    let after_colon = &tail[colon + 1..];
    let open = after_colon.find('"')?;
    let value = &after_colon[open + 1..];
    let close = value.find('"')?;
    Some(value[..close].to_owned())
}
