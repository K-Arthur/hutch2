//! Signal and layout scan routines split from `qc/mod.rs`.

use std::path::Path;
use std::time::Duration;

use crate::analyze::detect_silences;
use crate::error::EngineResult;
use crate::probe;
use crate::sync;

use super::detectors::{self, LoudnessStats};
use super::{QcFinding, QcRequest, push_finding, safe_zone};

pub(super) fn scan_sync(
    ffmpeg: &Path,
    ffprobe: &Path,
    path: &Path,
    probe: &probe::ProbeReport,
    request: &QcRequest,
    findings: &mut Vec<QcFinding>,
    checks_run: &mut Vec<String>,
) -> Option<f64> {
    checks_run.push("av_sync_drift".to_string());
    if let Some((drift_us, detail)) =
        detectors::check_sync_drift_timing(ffprobe, path, probe, request.max_sync_drift_ms)
    {
        push_finding(findings, "sync_drift", 0, 0, "block", detail);
        return Some((drift_us as f64) / 1000.0);
    }
    let ref_path = request.reference_path.as_deref()?;
    let aligned = sync::measure_offset(ffmpeg, Path::new(ref_path), path, 5_000, 30).ok()?;
    if aligned.offset_ms.abs() > request.max_sync_drift_ms {
        push_finding(
            findings,
            "sync_drift",
            0,
            0,
            "block",
            format!(
                "reference audio sync offset is {:.1} ms (limit {:.1} ms)",
                aligned.offset_ms, request.max_sync_drift_ms
            ),
        );
    }
    Some(aligned.offset_ms)
}

pub(super) fn scan_video(
    ffmpeg: &Path,
    path: &Path,
    duration_us: u64,
    findings: &mut Vec<QcFinding>,
    checks_run: &mut Vec<String>,
) -> EngineResult<()> {
    checks_run.push("blackdetect".to_string());
    for gap in detectors::detect_black_frames(ffmpeg, path, duration_us)? {
        push_finding(
            findings,
            "black_frame",
            gap.start_us,
            gap.duration_us,
            "block",
            format!(
                "black frame interval of {:.2}s at {:.2}s",
                gap.duration_us as f64 / 1_000_000.0,
                gap.start_us as f64 / 1_000_000.0
            ),
        );
    }
    checks_run.push("freezedetect".to_string());
    for freeze in detectors::detect_frozen_frames(ffmpeg, path, duration_us)? {
        let sev = if freeze.duration_us >= 1_500_000 {
            "block"
        } else {
            "warn"
        };
        push_finding(
            findings,
            "frozen_frame",
            freeze.start_us,
            freeze.duration_us,
            sev,
            format!(
                "frozen frame interval of {:.2}s at {:.2}s",
                freeze.duration_us as f64 / 1_000_000.0,
                freeze.start_us as f64 / 1_000_000.0
            ),
        );
    }
    Ok(())
}

pub(super) fn scan_audio(
    ffmpeg: &Path,
    path: &Path,
    duration_us: u64,
    request: &QcRequest,
    findings: &mut Vec<QcFinding>,
    checks_run: &mut Vec<String>,
) -> EngineResult<LoudnessStats> {
    checks_run.push("ebur128_loudness".to_string());
    let stats = detectors::measure_ebur128(ffmpeg, path)?;
    if let Some(lufs) = stats.integrated_lufs
        && (lufs - request.target_lufs).abs() > request.lufs_tolerance_lu
    {
        push_finding(
            findings,
            "loudness_violation",
            0,
            duration_us,
            "block",
            format!(
                "integrated loudness {lufs:.1} LUFS deviates from target {:.1} +/- {:.1} LU",
                request.target_lufs, request.lufs_tolerance_lu
            ),
        );
    }
    if let Some(tp) = stats.true_peak_dbtp
        && tp > request.max_true_peak_dbtp
    {
        push_finding(
            findings,
            "true_peak_violation",
            0,
            duration_us,
            "block",
            format!(
                "true peak {tp:.2} dBTP exceeds limit {:.2} dBTP",
                request.max_true_peak_dbtp
            ),
        );
    }
    scan_tails_and_clipping(ffmpeg, path, duration_us, findings, checks_run);
    Ok(stats)
}

fn scan_tails_and_clipping(
    ffmpeg: &Path,
    path: &Path,
    duration_us: u64,
    findings: &mut Vec<QcFinding>,
    checks_run: &mut Vec<String>,
) {
    checks_run.push("silent_and_clipped_tails".to_string());
    scan_silent_tails(ffmpeg, path, duration_us, findings);
    scan_clipping(ffmpeg, path, duration_us, findings);
}

fn scan_silent_tails(ffmpeg: &Path, path: &Path, duration_us: u64, findings: &mut Vec<QcFinding>) {
    let Ok(silences) = detect_silences(
        ffmpeg,
        path,
        -45.0,
        250,
        duration_us,
        Duration::from_secs(30),
    ) else {
        return;
    };
    for s in silences {
        let dur = s.end_us.saturating_sub(s.start_us);
        let is_head = s.start_us <= 50_000 && dur >= 400_000;
        let is_tail = s.end_us >= duration_us.saturating_sub(50_000) && dur >= 400_000;
        if is_head || is_tail {
            let where_label = if is_head { "leading" } else { "trailing" };
            push_finding(
                findings,
                "silent_tail",
                s.start_us,
                dur,
                "warn",
                format!("{where_label} silence of {:.2}s", dur as f64 / 1_000_000.0),
            );
        }
    }
}

fn scan_clipping(ffmpeg: &Path, path: &Path, duration_us: u64, findings: &mut Vec<QcFinding>) {
    if let Ok(stats) = detectors::measure_astats_window(ffmpeg, path, None, None)
        && stats.peak_db.is_some_and(|p| p >= -0.3)
    {
        push_finding(
            findings,
            "clipped_audio",
            0,
            duration_us,
            "block",
            format!(
                "audio peak {:.2} dB indicates clipping",
                stats.peak_db.unwrap_or(0.0)
            ),
        );
    }
    if duration_us > 150_000 {
        let tail_start = duration_us.saturating_sub(100_000);
        if let Ok(tail) =
            detectors::measure_astats_window(ffmpeg, path, Some(tail_start), Some(100_000))
            && tail.rms_db.is_some_and(|r| r > -12.0)
        {
            push_finding(
                findings,
                "clipped_tail",
                tail_start,
                100_000,
                "warn",
                format!(
                    "abrupt tail RMS {:.1} dB at end of file",
                    tail.rms_db.unwrap_or(0.0)
                ),
            );
        }
    }
}

pub(super) fn scan_safe_zone(
    width: Option<u32>,
    height: Option<u32>,
    request: &QcRequest,
    findings: &mut Vec<QcFinding>,
    checks_run: &mut Vec<String>,
) {
    let (Some(preset), Some(cues), Some(w), Some(h)) = (
        request.safe_zone.as_deref(),
        request.cues.as_deref(),
        width,
        height,
    ) else {
        return;
    };
    checks_run.push("safe_zone_overlap".to_string());
    let margin_v = request.caption_margin_v.unwrap_or(24);
    for v in
        safe_zone::check_caption_overlap(preset, w, h, margin_v, request.caption_font_size, cues)
    {
        push_finding(findings, "safe_zone_overlap", v.at_us, 0, "block", v.detail);
    }
}
