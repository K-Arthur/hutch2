//! Upstream pins: FFmpeg/ffprobe version + SHA-256 verification against
//! `media/upstream.lock.json`, plus encoder/hwaccel inventory detection.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::engine_cache::{self, Inspection};
use crate::error::{EngineError, EngineResult};
use crate::proc::{run_capture, sha256_file};

const LOCK_JSON: &str = include_str!("../upstream.lock.json");
const VERSION_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Deserialize)]
pub struct UpstreamLock {
    pub schema: u32,
    pub upstreams: Upstreams,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Upstreams {
    pub ffmpeg: FfmpegPin,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FfmpegPin {
    pub repo: String,
    pub tag: String,
    pub commit: String,
    pub license: String,
    pub verified_builds: Vec<VerifiedBuild>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VerifiedBuild {
    pub platform: String,
    pub version: String,
    pub ffmpeg_sha256: String,
    pub ffprobe_sha256: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInfo {
    pub path: String,
    pub version: String,
    pub version_line: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinStatus {
    pub expected_version: String,
    pub commit: String,
    pub tag: String,
    pub license: String,
    pub relaxed: bool,
    pub pinned: bool,
    pub build_verified: bool,
    pub build_platform: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capabilities {
    pub schema: u32,
    pub ffmpeg: ToolInfo,
    pub ffprobe: ToolInfo,
    pub pin: PinStatus,
    pub encoders: Vec<String>,
    pub hwaccels: Vec<String>,
}

pub fn load_lock() -> EngineResult<UpstreamLock> {
    use serde_json::Value;
    let value: Value = serde_json::from_str(LOCK_JSON)
        .map_err(|error| EngineError::new("engine_lock_invalid", error.to_string()))?;
    let ffmpeg = value
        .get("upstreams")
        .and_then(|item| item.get("ffmpeg"))
        .cloned()
        .ok_or_else(|| EngineError::new("engine_lock_invalid", "missing ffmpeg pin"))?;
    let lock = serde_json::from_value::<UpstreamLock>(serde_json::json!({
        "schema": value.get("schema").cloned().unwrap_or(Value::from(1)),
        "upstreams": {"ffmpeg": ffmpeg},
    }))
    .map_err(|error| EngineError::new("engine_lock_invalid", error.to_string()))?;
    Ok(lock)
}

pub fn inspect_engine(ffmpeg: &Path, ffprobe: &Path, relaxed: bool) -> EngineResult<Capabilities> {
    inspect_engine_cached(ffmpeg, ffprobe, relaxed, None)
}

/// Like [`inspect_engine`], reusing a previous inspection from `cache_dir`
/// when both binaries are unchanged. The pin check below always runs on the
/// (cached or fresh) result, so a cache hit can never admit an unpinned build.
pub fn inspect_engine_cached(
    ffmpeg: &Path,
    ffprobe: &Path,
    relaxed: bool,
    cache_dir: Option<&Path>,
) -> EngineResult<Capabilities> {
    let lock = load_lock()?;
    let Inspection {
        ffmpeg: ffmpeg_info,
        ffprobe: ffprobe_info,
        encoders,
        hwaccels,
    } = inspect_tools(ffmpeg, ffprobe, cache_dir)?;
    let pin = &lock.upstreams.ffmpeg;
    let matching = pin
        .verified_builds
        .iter()
        .find(|build| {
            build.ffmpeg_sha256 == ffmpeg_info.sha256 && build.ffprobe_sha256 == ffprobe_info.sha256
        })
        .cloned();
    let version_matches = ffmpeg_info.version == pin.tag && ffprobe_info.version == pin.tag;
    let pinned = version_matches && matching.is_some();
    if !relaxed && !pinned {
        return Err(unpinned_error(pin, &ffmpeg_info, &ffprobe_info));
    }
    let pin_status = PinStatus {
        expected_version: pin.tag.clone(),
        commit: pin.commit.clone(),
        tag: pin.tag.clone(),
        license: pin.license.clone(),
        relaxed,
        pinned,
        build_verified: matching.is_some(),
        build_platform: matching.map(|build| build.platform),
    };
    Ok(Capabilities {
        schema: 1,
        ffmpeg: ffmpeg_info,
        ffprobe: ffprobe_info,
        pin: pin_status,
        encoders,
        hwaccels,
    })
}

/// Spawn the tools to inspect them, unless `cache_dir` already holds the
/// answer for these exact binaries.
fn inspect_tools(
    ffmpeg: &Path,
    ffprobe: &Path,
    cache_dir: Option<&Path>,
) -> EngineResult<Inspection> {
    let key = match cache_dir {
        Some(_) => Some(engine_cache::key(ffmpeg, ffprobe)?),
        None => None,
    };
    if let (Some(dir), Some(key)) = (cache_dir, &key)
        && let Some(hit) = engine_cache::load(dir, key)
    {
        return Ok(hit);
    }
    let fresh = Inspection {
        ffmpeg: inspect_tool(ffmpeg, "ffmpeg")?,
        ffprobe: inspect_tool(ffprobe, "ffprobe")?,
        encoders: list_encoders(ffmpeg)?,
        hwaccels: list_hwaccels(ffmpeg)?,
    };
    if let (Some(dir), Some(key)) = (cache_dir, &key)
        && let Err(error) = engine_cache::store(dir, key, &fresh)
    {
        // A cache is an optimisation: never fail the operation, but say so.
        eprintln!(
            "hutch-media: engine cache not written to {}: {error}",
            dir.display()
        );
    }
    Ok(fresh)
}

fn unpinned_error(pin: &FfmpegPin, ffmpeg: &ToolInfo, ffprobe: &ToolInfo) -> EngineError {
    let platforms: Vec<&str> = pin
        .verified_builds
        .iter()
        .map(|build| build.platform.as_str())
        .collect();
    EngineError::new(
        "engine_unpinned",
        format!(
            "FFmpeg must match pinned {} (build {}); got ffmpeg {} / ffprobe {} with hashes {} / {}",
            pin.tag,
            platforms.join(","),
            ffmpeg.version,
            ffprobe.version,
            ffmpeg.sha256,
            ffprobe.sha256
        ),
    )
}

fn inspect_tool(path: &Path, name: &str) -> EngineResult<ToolInfo> {
    let args = vec!["-hide_banner".to_string(), "-version".to_string()];
    let captured = run_capture(path, &args, VERSION_TIMEOUT)?;
    if !captured.success() {
        return Err(EngineError::new(
            format!("{name}_failed"),
            format!(
                "{} -version exited with {:?}: {}",
                path.display(),
                captured.status,
                captured.tail(400)
            ),
        ));
    }
    let first_line = captured
        .stdout
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    let tokens: Vec<&str> = first_line.split_whitespace().collect();
    let version = match tokens.iter().position(|token| *token == "version") {
        Some(index) => tokens.get(index + 1).copied().unwrap_or("unknown"),
        None => tokens.get(1).copied().unwrap_or("unknown"),
    }
    .to_string();
    let sha256 = sha256_file(path)?;
    Ok(ToolInfo {
        path: path.display().to_string(),
        version,
        version_line: first_line,
        sha256,
    })
}

fn list_encoders(ffmpeg: &Path) -> EngineResult<Vec<String>> {
    let args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-encoders".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, VERSION_TIMEOUT)?;
    if !captured.success() {
        return Err(EngineError::new(
            "engine_encoders_failed",
            format!("cannot list encoders: {}", captured.tail(400)),
        ));
    }
    let mut names = BTreeSet::new();
    for line in captured.stdout.lines() {
        let mut parts = line.split_whitespace();
        let Some(flags) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        if is_encoder_flags(flags) {
            names.insert(name.to_string());
        }
    }
    Ok(names.into_iter().collect())
}

fn is_encoder_flags(flags: &str) -> bool {
    flags.len() == 6
        && flags.chars().all(|ch| {
            ch == 'V'
                || ch == 'A'
                || ch == 'S'
                || ch == 'F'
                || ch == 'X'
                || ch == 'B'
                || ch == 'D'
                || ch == '.'
                || ch == 'T'
                || ch == 'L'
        })
}

fn list_hwaccels(ffmpeg: &Path) -> EngineResult<Vec<String>> {
    let args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-hwaccels".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, VERSION_TIMEOUT)?;
    if !captured.success() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for line in captured.stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.ends_with(':') || trimmed.contains(' ') {
            continue;
        }
        names.push(trimmed.to_string());
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::LOCK_JSON;

    fn is_commit_sha(text: &str) -> bool {
        text.len() == 40
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    }

    /// Offline guard for the "pin exact commits" requirement. It cannot ask
    /// GitHub whether a hash is a commit (an annotated tag *object* hash looks
    /// identical), so it checks shape, completeness and that a recorded
    /// `tag_object` is never also used as the commit.
    #[test]
    fn every_upstream_pin_names_tag_commit_license_and_role() {
        let lock: Value = serde_json::from_str(LOCK_JSON).expect("lock parses");
        let upstreams = lock["upstreams"].as_object().expect("upstreams object");
        for name in [
            "ffmpeg",
            "opentimelineio",
            "whisper.cpp",
            "auto-editor",
            "libass",
        ] {
            let entry = upstreams
                .get(name)
                .unwrap_or_else(|| panic!("{name} missing"));
            let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or("");
            assert!(!text("tag").is_empty(), "{name}: tag");
            assert!(
                is_commit_sha(text("commit")),
                "{name}: commit must be 40 hex"
            );
            assert!(
                text("repo").starts_with("https://github.com/"),
                "{name}: repo"
            );
            assert!(!text("license").is_empty(), "{name}: license");
            assert!(!text("role").is_empty(), "{name}: role");
            if let Some(tag_object) = entry.get("tag_object").and_then(Value::as_str) {
                assert!(
                    is_commit_sha(tag_object),
                    "{name}: tag_object must be 40 hex"
                );
                assert_ne!(tag_object, text("commit"), "{name}: commit is a tag object");
            }
        }
    }
}
