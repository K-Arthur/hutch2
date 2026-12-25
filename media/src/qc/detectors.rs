//! Automated QC signal detectors: blackdetect, freezedetect, ebur128 true
//! peak/LUFS, silencedetect tails, astats clipping, and A/V sync drift.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::EngineResult;
use crate::probe::ProbeReport;
use crate::proc::run_capture;

const SCAN_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Interval {
    pub start_us: u64,
    pub end_us: u64,
    pub duration_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoudnessStats {
    pub integrated_lufs: Option<f64>,
    pub lra_lu: Option<f64>,
    pub true_peak_dbtp: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioPeakStats {
    pub peak_db: Option<f64>,
    pub rms_db: Option<f64>,
    pub dc_offset: Option<f64>,
    pub flat_factor: Option<f64>,
}

pub fn detect_black_frames(
    ffmpeg: &Path,
    path: &Path,
    duration_us: u64,
) -> EngineResult<Vec<Interval>> {
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        path.display().to_string(),
        "-an".to_string(),
        "-vf".to_string(),
        "blackdetect=d=0.08:pix_th=0.10".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, SCAN_TIMEOUT)?;
    Ok(parse_black_intervals(&captured.stderr, duration_us))
}

fn parse_black_intervals(stderr: &str, duration_us: u64) -> Vec<Interval> {
    let mut out = Vec::new();
    for line in stderr.lines() {
        if !line.contains("black_start:") {
            continue;
        }
        let Some(start_us) = extract_us(line, "black_start:") else {
            continue;
        };
        let end_us = extract_us(line, "black_end:").unwrap_or(duration_us);
        let dur_us =
            extract_us(line, "black_duration:").unwrap_or_else(|| end_us.saturating_sub(start_us));
        out.push(Interval {
            start_us,
            end_us: end_us.max(start_us),
            duration_us: dur_us,
        });
    }
    out
}

pub fn detect_frozen_frames(
    ffmpeg: &Path,
    path: &Path,
    duration_us: u64,
) -> EngineResult<Vec<Interval>> {
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        path.display().to_string(),
        "-an".to_string(),
        "-vf".to_string(),
        "freezedetect=n=-60dB:d=0.5".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, SCAN_TIMEOUT)?;
    Ok(parse_freeze_intervals(&captured.stderr, duration_us))
}

fn parse_freeze_intervals(stderr: &str, duration_us: u64) -> Vec<Interval> {
    let mut out = Vec::new();
    let mut pending: Option<u64> = None;
    for line in stderr.lines() {
        if let Some(start) = extract_us(line, "lavfi.freezedetect.freeze_start:") {
            pending = Some(start);
        }
        if let Some(end) = extract_us(line, "lavfi.freezedetect.freeze_end:")
            && let Some(start) = pending.take()
        {
            out.push(Interval {
                start_us: start,
                end_us: end.max(start),
                duration_us: end.saturating_sub(start),
            });
        }
    }
    if let Some(start) = pending
        && duration_us > start
    {
        out.push(Interval {
            start_us: start,
            end_us: duration_us,
            duration_us: duration_us - start,
        });
    }
    out
}

pub fn measure_ebur128(ffmpeg: &Path, path: &Path) -> EngineResult<LoudnessStats> {
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        path.display().to_string(),
        "-vn".to_string(),
        "-af".to_string(),
        "ebur128=peak=true:framelog=quiet".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, SCAN_TIMEOUT)?;
    Ok(parse_ebur128(&captured.stderr))
}

pub fn parse_ebur128(stderr: &str) -> LoudnessStats {
    let mut integrated = None;
    let mut lra = None;
    let mut true_peak = None;
    let mut in_true_peak = false;
    for line in stderr.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("True peak:") {
            in_true_peak = true;
            continue;
        }
        if trimmed.starts_with("I:") && trimmed.contains("LUFS") {
            in_true_peak = false;
            integrated = first_number(trimmed.trim_start_matches("I:"));
        } else if trimmed.starts_with("LRA:") && trimmed.contains("LU") {
            in_true_peak = false;
            lra = first_number(trimmed.trim_start_matches("LRA:"));
        } else if in_true_peak && trimmed.starts_with("Peak:") && trimmed.contains("dBFS") {
            true_peak = first_number(trimmed.trim_start_matches("Peak:"));
            in_true_peak = false;
        }
    }
    LoudnessStats {
        integrated_lufs: integrated,
        lra_lu: lra,
        true_peak_dbtp: true_peak,
    }
}

pub fn measure_astats_window(
    ffmpeg: &Path,
    path: &Path,
    start_us: Option<u64>,
    duration_us: Option<u64>,
) -> EngineResult<AudioPeakStats> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
    ];
    if let Some(start) = start_us {
        args.extend([
            "-ss".to_string(),
            format!("{:.6}", start as f64 / 1_000_000.0),
        ]);
    }
    if let Some(dur) = duration_us {
        args.extend(["-t".to_string(), format!("{:.6}", dur as f64 / 1_000_000.0)]);
    }
    args.extend([
        "-i".to_string(),
        path.display().to_string(),
        "-vn".to_string(),
        "-af".to_string(),
        "astats=metadata=0:reset=0".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ]);
    let captured = run_capture(ffmpeg, &args, SCAN_TIMEOUT)?;
    Ok(parse_astats(&captured.stderr))
}

pub fn parse_astats(stderr: &str) -> AudioPeakStats {
    let mut peak_db = None;
    let mut rms_db = None;
    let mut dc_offset = None;
    let mut flat_factor = None;
    let mut in_overall = false;
    for line in stderr.lines() {
        let trimmed = line.trim();
        if trimmed.contains("Overall") {
            in_overall = true;
            continue;
        }
        if !in_overall && peak_db.is_some() {
            continue;
        }
        if let Some(rest) = trimmed.split("Peak level dB:").nth(1) {
            peak_db = first_number(rest);
        } else if let Some(rest) = trimmed.split("RMS level dB:").nth(1) {
            rms_db = first_number(rest);
        } else if let Some(rest) = trimmed.split("DC offset:").nth(1) {
            dc_offset = first_number(rest);
        } else if let Some(rest) = trimmed.split("Flat factor:").nth(1) {
            flat_factor = first_number(rest);
        }
    }
    AudioPeakStats {
        peak_db,
        rms_db,
        dc_offset,
        flat_factor,
    }
}

pub fn check_sync_drift_timing(
    ffprobe: &Path,
    path: &Path,
    probe: &ProbeReport,
    max_drift_ms: f64,
) -> Option<(i64, String)> {
    if probe.video.is_none() || probe.audio.is_none() {
        return None;
    }
    let timing = crate::probe::probe_stream_timing(ffprobe, path).ok()?;
    if let (Some(vs), Some(as_start)) = (timing.video_start_us, timing.audio_start_us) {
        let drift_us = as_start - vs;
        let drift_ms = (drift_us.abs() as f64) / 1000.0;
        if drift_ms > max_drift_ms {
            return Some((
                drift_us,
                format!(
                    "audio/video stream start_time offset is {drift_ms:.1} ms (limit {max_drift_ms:.1} ms)"
                ),
            ));
        }
    }
    if let (Some(vd), Some(ad)) = (timing.video_duration_us, timing.audio_duration_us) {
        let diff_us = vd.abs_diff(ad) as i64;
        let diff_ms = (diff_us as f64) / 1000.0;
        if diff_ms > max_drift_ms.max(150.0) {
            return Some((
                diff_us,
                format!("audio/video stream duration mismatch is {diff_ms:.1} ms"),
            ));
        }
    }
    None
}

fn extract_us(line: &str, marker: &str) -> Option<u64> {
    let rest = line.split(marker).nth(1)?.trim_start();
    let token = rest
        .split(|ch: char| ch.is_whitespace() || ch == '|')
        .next()?;
    let secs: f64 = token.parse().ok()?;
    if !secs.is_finite() || secs < 0.0 {
        return None;
    }
    Some((secs * 1_000_000.0).round() as u64)
}

fn first_number(text: &str) -> Option<f64> {
    let token = text.split_whitespace().next()?;
    if token.eq_ignore_ascii_case("-inf") || token.eq_ignore_ascii_case("inf") {
        return None;
    }
    let val: f64 = token.parse().ok()?;
    val.is_finite().then_some(val)
}
