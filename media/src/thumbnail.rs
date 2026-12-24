//! Frame extraction (thumbnails / keyframe grabs) from a source or render.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult, invalid};
use crate::probe::{self, ProbeReport};
use crate::proc::{file_exists_file, run_capture};

const THUMBNAIL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThumbnailRequest {
    pub path: String,
    pub at_us: u64,
    pub output_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailResult {
    pub path: String,
    pub at_us: u64,
    pub size_bytes: u64,
    pub duration_us: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

pub fn thumbnail(
    ffmpeg: &Path,
    ffprobe: &Path,
    request: &ThumbnailRequest,
) -> EngineResult<ThumbnailResult> {
    let input = Path::new(&request.path);
    let probe = probe_source(ffprobe, input, request.at_us)?;
    let output = Path::new(&request.output_path);
    let encoder = output_encoder(input, output)?;
    let args = thumbnail_args(input, output, request.at_us, encoder);
    let captured = run_capture(ffmpeg, &args, THUMBNAIL_TIMEOUT)?;
    let size_bytes = if captured.success() {
        output.metadata().map(|meta| meta.len()).unwrap_or(0)
    } else {
        0
    };
    if !captured.success() || size_bytes == 0 {
        let _ = fs::remove_file(output);
        return Err(EngineError::new(
            "thumbnail_failed",
            format!("frame extraction failed: {}", captured.tail(400)),
        ));
    }
    Ok(ThumbnailResult {
        path: output.display().to_string(),
        at_us: request.at_us,
        size_bytes,
        duration_us: probe.duration_us,
        width: probe.video.as_ref().map(|video| video.width),
        height: probe.video.as_ref().map(|video| video.height),
    })
}

fn probe_source(ffprobe: &Path, input: &Path, at_us: u64) -> EngineResult<ProbeReport> {
    if !file_exists_file(input) {
        return Err(invalid(
            "source_missing",
            format!("thumbnail source does not exist: {}", input.display()),
        ));
    }
    let probe = probe::probe(ffprobe, input)?;
    if probe.video.is_none() {
        return Err(invalid("unsupported_media", "source has no video stream"));
    }
    if at_us > probe.duration_us.saturating_add(1_000) {
        return Err(invalid(
            "invalid_thumbnail_request",
            format!("at_us {at_us} exceeds duration {}", probe.duration_us),
        ));
    }
    Ok(probe)
}

fn output_encoder(input: &Path, output: &Path) -> EngineResult<&'static str> {
    let extension = output
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let encoder = match extension.as_str() {
        "png" => "png",
        "jpg" | "jpeg" => "mjpeg",
        _ => {
            return Err(invalid(
                "invalid_thumbnail_request",
                "output_path must end in .png, .jpg or .jpeg",
            ));
        }
    };
    if let Some(parent) = output.parent()
        && !parent.is_dir()
    {
        return Err(invalid(
            "output_dir_missing",
            format!("output directory does not exist: {}", parent.display()),
        ));
    }
    if output == input || output.exists() {
        return Err(invalid(
            "output_exists",
            format!("thumbnail output already exists: {}", output.display()),
        ));
    }
    Ok(encoder)
}

fn thumbnail_args(input: &Path, output: &Path, at_us: u64, encoder: &str) -> Vec<String> {
    vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-y".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-ss".to_string(),
        format!("{:.6}", at_us as f64 / 1_000_000.0),
        "-i".to_string(),
        input.display().to_string(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-c:v".to_string(),
        encoder.to_string(),
        output.display().to_string(),
    ]
}
