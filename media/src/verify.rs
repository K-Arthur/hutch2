//! Output verification hooks: streams, dimensions, duration, loudness and
//! keyframe/frame grabs, used by render completion and the agent verify tool.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::analyze::UniqueDir;
use crate::error::{EngineError, EngineResult};
use crate::probe::{self, ProbeReport};
use crate::proc::{file_exists_file, run_capture};

const VERIFY_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Expect {
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default = "default_true")]
    pub require_video: bool,
    #[serde(default = "default_true")]
    pub require_audio: bool,
    #[serde(default)]
    pub duration_us: Option<u64>,
    #[serde(default = "default_tolerance")]
    pub duration_tolerance_us: u64,
    #[serde(default)]
    pub loudness_lufs: Option<f64>,
    #[serde(default = "default_loudness_tolerance")]
    pub loudness_tolerance_lu: f64,
    #[serde(default)]
    pub grabs_us: Vec<u64>,
    #[serde(default = "default_min_size")]
    pub min_size_bytes: u64,
}

fn default_true() -> bool {
    true
}

fn default_tolerance() -> u64 {
    150_000
}

fn default_loudness_tolerance() -> f64 {
    3.0
}

fn default_min_size() -> u64 {
    64
}

impl Default for Expect {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            require_video: true,
            require_audio: true,
            duration_us: None,
            duration_tolerance_us: default_tolerance(),
            loudness_lufs: None,
            loudness_tolerance_lu: default_loudness_tolerance(),
            grabs_us: Vec::new(),
            min_size_bytes: default_min_size(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyCheck {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyReport {
    pub ok: bool,
    pub checks: Vec<VerifyCheck>,
    pub duration_us: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_audio: bool,
    pub loudness_lufs: Option<f64>,
    pub probe: Option<ProbeReport>,
}

pub fn verify_file(
    ffmpeg: &Path,
    ffprobe: &Path,
    path: &Path,
    expect: &Expect,
    temp_root: Option<&Path>,
) -> EngineResult<VerifyReport> {
    let mut checks = Vec::new();
    let size = fs::metadata(path)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .unwrap_or(0);
    push(
        &mut checks,
        "file_exists",
        size >= expect.min_size_bytes && file_exists_file(path),
        format!("{} bytes at {}", size, path.display()),
    );
    if !file_exists_file(path) {
        return Ok(report(checks, None, None));
    }
    let probe = match probe::probe(ffprobe, path) {
        Ok(probe) => {
            push(&mut checks, "probe", true, "ffprobe parsed".to_string());
            probe
        }
        Err(error) => {
            push(&mut checks, "probe", false, error.message);
            return Ok(report(checks, None, None));
        }
    };
    check_streams(&mut checks, &probe, expect);
    check_media_bounds(&mut checks, &probe, expect);
    let temp_root = temp_root
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let work = UniqueDir::create(&temp_root, "verify")?;
    let loudness = check_loudness(ffmpeg, path, &probe, expect, &mut checks)?;
    check_grabs(ffmpeg, path, &probe, expect, &work.path, &mut checks)?;
    Ok(report(checks, Some(probe), loudness))
}

fn check_streams(checks: &mut Vec<VerifyCheck>, probe: &ProbeReport, expect: &Expect) {
    let video_ok = !expect.require_video || probe.video.is_some();
    push(
        checks,
        "video_stream",
        video_ok,
        probe
            .video
            .as_ref()
            .map(|item| format!("{} {}x{}", item.codec, item.width, item.height))
            .unwrap_or_else(|| "no video stream".to_string()),
    );
    let audio_ok = !expect.require_audio || probe.audio.is_some();
    push(
        checks,
        "audio_stream",
        audio_ok,
        probe
            .audio
            .as_ref()
            .map(|item| format!("{} {} Hz", item.codec, item.sample_rate.unwrap_or(0)))
            .unwrap_or_else(|| "no audio stream".to_string()),
    );
}

fn check_media_bounds(checks: &mut Vec<VerifyCheck>, probe: &ProbeReport, expect: &Expect) {
    if let (Some(width), Some(height)) = (expect.width, expect.height) {
        let passed = probe
            .video
            .as_ref()
            .is_some_and(|video| video.width == width && video.height == height);
        push(
            checks,
            "dimensions",
            passed,
            format!("expected {width}x{height}"),
        );
    }
    if let Some(expected_us) = expect.duration_us {
        let diff = probe.duration_us.abs_diff(expected_us);
        let passed = diff <= expect.duration_tolerance_us;
        push(
            checks,
            "duration",
            passed,
            format!(
                "expected {} us +/- {} us, got {} us (diff {} us)",
                expected_us, expect.duration_tolerance_us, probe.duration_us, diff
            ),
        );
    }
}

fn check_loudness(
    ffmpeg: &Path,
    path: &Path,
    probe: &ProbeReport,
    expect: &Expect,
    checks: &mut Vec<VerifyCheck>,
) -> EngineResult<Option<f64>> {
    let Some(target) = expect.loudness_lufs else {
        return Ok(None);
    };
    let measured = if probe.audio.is_some() {
        measure_loudness(ffmpeg, path)?
    } else {
        None
    };
    let passed =
        measured.is_some_and(|value| (value - target).abs() <= expect.loudness_tolerance_lu);
    let detail = format!(
        "target {:.1} LUFS +/- {:.1}, measured {}",
        target,
        expect.loudness_tolerance_lu,
        measured
            .map(|value| format!("{value:.1}"))
            .unwrap_or_else(|| "unavailable".to_string())
    );
    push(checks, "loudness", passed, detail);
    Ok(measured)
}

fn check_grabs(
    ffmpeg: &Path,
    path: &Path,
    probe: &ProbeReport,
    expect: &Expect,
    work: &Path,
    checks: &mut Vec<VerifyCheck>,
) -> EngineResult<()> {
    let mut grabs = expect.grabs_us.clone();
    if grabs.is_empty() {
        grabs = vec![0, probe.duration_us / 2];
    }
    if grabs.len() > 8 {
        return Err(EngineError::new(
            "invalid_verify_request",
            "at most 8 frame grabs are allowed",
        ));
    }
    for (index, at_us) in grabs.iter().enumerate() {
        let (grabbed, at) = grab_frame(ffmpeg, path, *at_us, probe.duration_us, index, work)?;
        push(
            checks,
            &format!("frame_grab_{index}"),
            grabbed,
            format!("at {at} us (#{index})"),
        );
    }
    Ok(())
}

fn grab_frame(
    ffmpeg: &Path,
    path: &Path,
    at_us: u64,
    duration_us: u64,
    index: usize,
    work: &Path,
) -> EngineResult<(bool, u64)> {
    let mut at = at_us.min(duration_us.saturating_sub(25_000));
    if at_us == 0 {
        at = 0;
    }
    let output = work.join(format!("grab-{index}.png"));
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-y".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-ss".to_string(),
        format!("{:.6}", at as f64 / 1_000_000.0),
        "-i".to_string(),
        path.display().to_string(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-c:v".to_string(),
        "png".to_string(),
        output.display().to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, VERIFY_TIMEOUT)?;
    let grabbed = captured.status == Some(0)
        && output
            .metadata()
            .map(|meta| meta.is_file() && meta.len() > 64)
            .unwrap_or(false);
    Ok((grabbed, at))
}

pub fn measure_loudness(ffmpeg: &Path, path: &Path) -> EngineResult<Option<f64>> {
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        path.display().to_string(),
        "-vn".to_string(),
        "-af".to_string(),
        "ebur128=framelog=quiet".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, VERIFY_TIMEOUT)?;
    if captured.timed_out {
        return Ok(None);
    }
    Ok(parse_loudness(&captured.stderr))
}

fn parse_loudness(stderr: &str) -> Option<f64> {
    let mut value = None;
    for line in stderr.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("I:") || !trimmed.contains("LUFS") {
            continue;
        }
        let rest = trimmed.trim_start_matches("I:").trim();
        if let Some(token) = rest.split_whitespace().next()
            && let Ok(parsed) = token.parse::<f64>()
            && parsed.is_finite()
        {
            value = Some(parsed);
        }
    }
    value
}

fn push(checks: &mut Vec<VerifyCheck>, name: &str, passed: bool, detail: String) {
    checks.push(VerifyCheck {
        name: name.to_string(),
        passed,
        detail,
    });
}

fn report(
    checks: Vec<VerifyCheck>,
    probe: Option<ProbeReport>,
    loudness: Option<f64>,
) -> VerifyReport {
    let ok = !checks.is_empty() && checks.iter().all(|check| check.passed);
    let (duration_us, width, height, has_audio) = match &probe {
        Some(probe) => (
            Some(probe.duration_us),
            probe.video.as_ref().map(|video| video.width),
            probe.video.as_ref().map(|video| video.height),
            probe.audio.is_some(),
        ),
        None => (None, None, None, false),
    };
    VerifyReport {
        ok,
        checks,
        duration_us,
        width,
        height,
        has_audio,
        loudness_lufs: loudness,
        probe,
    }
}
