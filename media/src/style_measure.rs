//! Style measurement helper for `style_analyze`: inspects a reference video's
//! loudness, true peak, shot lengths, silences, aspect ratio, and VFR flag.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::analyze::{detect_scenes, detect_silences};
use crate::error::EngineResult;
use crate::probe;
use crate::qc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleMeasureRequest {
    pub path: String,
    #[serde(default = "default_scene_threshold")]
    pub scene_threshold: f64,
    #[serde(default = "default_silence_db")]
    pub silence_db: f64,
    #[serde(default = "default_min_silence_ms")]
    pub min_silence_ms: u64,
}

fn default_scene_threshold() -> f64 {
    0.30
}

fn default_silence_db() -> f64 {
    -35.0
}

fn default_min_silence_ms() -> u64 {
    300
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StyleMeasurement {
    pub path: String,
    pub duration_us: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub aspect_ratio: String,
    pub fps: Option<String>,
    pub vfr: bool,
    pub shot_count: usize,
    pub avg_shot_length_s: f64,
    pub median_shot_length_s: f64,
    pub silence_count: usize,
    pub median_pause_ms: u64,
    pub integrated_lufs: Option<f64>,
    pub true_peak_dbtp: Option<f64>,
    pub lra_lu: Option<f64>,
}

pub fn measure_style(
    ffmpeg: &Path,
    ffprobe: &Path,
    request: &StyleMeasureRequest,
) -> EngineResult<StyleMeasurement> {
    let path = Path::new(&request.path);
    let report = probe::probe(ffprobe, path)?;
    let vfr = report.vfr || probe::detect_packet_vfr(ffprobe, path).unwrap_or(false);
    let (shot_count, avg_shot, med_shot) = measure_shots(ffmpeg, path, &report, request);
    let (silence_count, median_pause_ms) = measure_pauses(ffmpeg, path, &report, request);
    let loudness = report
        .audio
        .as_ref()
        .and_then(|_| qc::measure_loudness_stats(ffmpeg, path).ok());
    Ok(StyleMeasurement {
        path: report.path,
        duration_us: report.duration_us,
        width: report.video.as_ref().map(|v| v.width),
        height: report.video.as_ref().map(|v| v.height),
        aspect_ratio: report.aspect_ratio,
        fps: report.video.as_ref().map(|v| v.fps.clone()),
        vfr,
        shot_count,
        avg_shot_length_s: avg_shot,
        median_shot_length_s: med_shot,
        silence_count,
        median_pause_ms,
        integrated_lufs: loudness.as_ref().and_then(|l| l.integrated_lufs),
        true_peak_dbtp: loudness.as_ref().and_then(|l| l.true_peak_dbtp),
        lra_lu: loudness.as_ref().and_then(|l| l.lra_lu),
    })
}

fn measure_shots(
    ffmpeg: &Path,
    path: &Path,
    report: &probe::ProbeReport,
    req: &StyleMeasureRequest,
) -> (usize, f64, f64) {
    let scenes = if report.video.is_some() {
        detect_scenes(ffmpeg, path, req.scene_threshold, Duration::from_secs(60))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let shots = compute_shot_lengths(&scenes, report.duration_us);
    let avg = if shots.is_empty() {
        report.duration_us as f64 / 1_000_000.0
    } else {
        shots.iter().sum::<f64>() / shots.len() as f64
    };
    let med = median_f64(&shots).unwrap_or(avg);
    (shots.len().max(1), avg, med)
}

fn measure_pauses(
    ffmpeg: &Path,
    path: &Path,
    report: &probe::ProbeReport,
    req: &StyleMeasureRequest,
) -> (usize, u64) {
    if report.audio.is_none() {
        return (0, 0);
    }
    let silences = detect_silences(
        ffmpeg,
        path,
        req.silence_db,
        req.min_silence_ms,
        report.duration_us,
        Duration::from_secs(60),
    )
    .unwrap_or_default();
    let pauses: Vec<f64> = silences
        .iter()
        .map(|s| (s.end_us.saturating_sub(s.start_us) / 1_000) as f64)
        .collect();
    (
        silences.len(),
        median_f64(&pauses).unwrap_or(0.0).round() as u64,
    )
}

fn compute_shot_lengths(scenes: &[u64], duration_us: u64) -> Vec<f64> {
    let mut bounds = vec![0u64];
    for &t in scenes {
        if t > 0 && t < duration_us {
            bounds.push(t);
        }
    }
    bounds.push(duration_us);
    bounds.sort();
    bounds.dedup();
    bounds
        .windows(2)
        .map(|w| (w[1] - w[0]) as f64 / 1_000_000.0)
        .filter(|d| *d > 0.05)
        .collect()
}

fn median_f64(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        Some((sorted[mid - 1] + sorted[mid]) / 2.0)
    } else {
        Some(sorted[mid])
    }
}
