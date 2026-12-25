//! Non-destructive VFR → CFR normalization using pinned FFmpeg (`-fps_mode cfr`
//! and `aresample=async=1000:first_pts=0`). Source files are never mutated.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::encode;
use crate::error::{EngineError, EngineResult, invalid};
use crate::pin::Capabilities;
use crate::probe;
use crate::proc::{file_exists_file, run_capture, sha256_file};

const NORMALIZE_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalizeVfrRequest {
    pub path: String,
    pub output_path: String,
    #[serde(default)]
    pub target_fps: Option<String>,
    #[serde(default)]
    pub hw: Option<String>,
    #[serde(default)]
    pub force: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizeVfrReport {
    pub normalized: bool,
    pub was_vfr: bool,
    pub normalized_vfr: bool,
    pub source_path: String,
    pub source_sha256: String,
    pub output_path: String,
    pub output_sha256: String,
    pub target_fps: String,
    pub duration_us: u64,
    pub fps: String,
    pub encoder: String,
}

pub fn normalize_vfr(
    ffmpeg: &Path,
    ffprobe: &Path,
    cap: &Capabilities,
    request: &NormalizeVfrRequest,
) -> EngineResult<NormalizeVfrReport> {
    let source = Path::new(&request.path);
    let output = Path::new(&request.output_path);
    if !file_exists_file(source) {
        return Err(EngineError::new(
            "source_missing",
            format!("source does not exist: {}", source.display()),
        ));
    }
    ensure_distinct_paths(source, output)?;
    let source_probe = probe::probe(ffprobe, source)?;
    let video = source_probe
        .video
        .as_ref()
        .ok_or_else(|| invalid("unsupported_media", "source has no video stream"))?;
    let packet_vfr = probe::detect_packet_vfr(ffprobe, source).unwrap_or(false);
    let was_vfr = source_probe.vfr || packet_vfr;
    let source_sha256 = sha256_file(source)?;
    let target_fps = pick_target_fps(request.target_fps.as_deref(), video.fps_value)?;
    if !was_vfr && request.force != Some(true) {
        return Ok(NormalizeVfrReport {
            normalized: false,
            was_vfr: false,
            normalized_vfr: false,
            source_path: source.display().to_string(),
            source_sha256: source_sha256.clone(),
            output_path: source.display().to_string(),
            output_sha256: source_sha256,
            target_fps,
            duration_us: source_probe.duration_us,
            fps: video.fps.clone(),
            encoder: "none".to_string(),
        });
    }
    transcode_cfr(
        ffmpeg,
        ffprobe,
        cap,
        source,
        output,
        &target_fps,
        source_probe.audio.is_some(),
        request.hw.as_deref().unwrap_or("cpu"),
        source_sha256,
        was_vfr,
    )
}

#[allow(clippy::too_many_arguments)]
fn transcode_cfr(
    ffmpeg: &Path,
    ffprobe: &Path,
    cap: &Capabilities,
    source: &Path,
    output: &Path,
    target_fps: &str,
    has_audio: bool,
    hw: &str,
    source_sha256: String,
    was_vfr: bool,
) -> EngineResult<NormalizeVfrReport> {
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            EngineError::new("output_failed", format!("cannot create output dir: {err}"))
        })?;
    }
    let encoder = encode::choose_encoder(cap, hw, "final")
        .or_else(|_| encode::choose_encoder(cap, "cpu", "final"))?;
    let temp = output.with_extension(format!("cfr-{}.tmp.mp4", std::process::id()));
    let args = build_cfr_args(source, &temp, target_fps, has_audio, &encoder);
    let captured = run_capture(ffmpeg, &args, NORMALIZE_TIMEOUT)?;
    if captured.timed_out || captured.status != Some(0) {
        let _ = fs::remove_file(&temp);
        return Err(EngineError::new(
            "normalize_failed",
            format!("VFR->CFR failed: {}", captured.tail(400)),
        ));
    }
    let after = probe::probe(ffprobe, &temp)?;
    let still_vfr = after.vfr || probe::detect_packet_vfr(ffprobe, &temp).unwrap_or(false);
    fs::rename(&temp, output).map_err(|err| {
        let _ = fs::remove_file(&temp);
        EngineError::new("output_failed", format!("atomic rename failed: {err}"))
    })?;
    let output_sha256 = sha256_file(output)?;
    Ok(NormalizeVfrReport {
        normalized: true,
        was_vfr,
        normalized_vfr: still_vfr,
        source_path: source.display().to_string(),
        source_sha256,
        output_path: output.display().to_string(),
        output_sha256,
        target_fps: target_fps.to_string(),
        duration_us: after.duration_us,
        fps: after.video.map(|v| v.fps).unwrap_or_default(),
        encoder: encoder.name,
    })
}

fn build_cfr_args(
    source: &Path,
    temp: &Path,
    target_fps: &str,
    has_audio: bool,
    encoder: &encode::EncoderChoice,
) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-y".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        source.display().to_string(),
        "-fps_mode".to_string(),
        "cfr".to_string(),
        "-r".to_string(),
        target_fps.to_string(),
    ];
    args.extend(encode::video_encoder_args(encoder, "final"));
    if has_audio {
        args.extend([
            "-af".to_string(),
            "aresample=async=1000:first_pts=0".to_string(),
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "128k".to_string(),
            "-ar".to_string(),
            "48000".to_string(),
            "-ac".to_string(),
            "2".to_string(),
        ]);
    }
    args.extend([
        "-movflags".to_string(),
        "+faststart".to_string(),
        temp.display().to_string(),
    ]);
    args
}

fn pick_target_fps(explicit: Option<&str>, avg_fps: f64) -> EngineResult<String> {
    if let Some(fps) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let valid = probe::parse_rational(fps)
            .or_else(|| fps.parse::<f64>().ok())
            .is_some_and(|v| v.is_finite() && (1.0..=240.0).contains(&v));
        if !valid {
            return Err(invalid("invalid_fps", format!("invalid target_fps {fps}")));
        }
        return Ok(fps.to_string());
    }
    let snapped = if (23.0..24.5).contains(&avg_fps) {
        "24/1"
    } else if (24.5..27.0).contains(&avg_fps) {
        "25/1"
    } else if avg_fps > 45.0 {
        "60/1"
    } else {
        "30/1"
    };
    Ok(snapped.to_string())
}

fn ensure_distinct_paths(source: &Path, output: &Path) -> EngineResult<()> {
    let src_canon = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let out_canon = fs::canonicalize(output).unwrap_or_else(|_| output.to_path_buf());
    if src_canon == out_canon {
        return Err(EngineError::new(
            "output_overwrites_source",
            "CFR output path must differ from original source file",
        ));
    }
    Ok(())
}
