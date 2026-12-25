//! Verified `delivery-check` Self-QC engine: runs automated technical and
//! editorial detectors, attaches contact sheets + short audio peak stats for
//! every flagged timestamp, and reports `ready_for_delivery`.

mod detectors;
mod evidence;
pub mod safe_zone;
mod scans;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::captions::Cue;
use crate::error::{EngineError, EngineResult};
use crate::probe;
use crate::proc::file_exists_file;

pub use detectors::{AudioPeakStats, LoudnessStats};
pub use evidence::QcEvidence;

const MAX_EVIDENCE_WINDOWS: usize = 12;

pub fn measure_loudness_stats(ffmpeg: &Path, path: &Path) -> EngineResult<LoudnessStats> {
    detectors::measure_ebur128(ffmpeg, path)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QcRequest {
    pub path: String,
    #[serde(default = "default_lufs")]
    pub target_lufs: f64,
    #[serde(default = "default_lufs_tol")]
    pub lufs_tolerance_lu: f64,
    #[serde(default = "default_true_peak")]
    pub max_true_peak_dbtp: f64,
    #[serde(default = "default_max_drift_ms")]
    pub max_sync_drift_ms: f64,
    #[serde(default)]
    pub reference_path: Option<String>,
    #[serde(default)]
    pub safe_zone: Option<String>,
    #[serde(default)]
    pub cues: Option<Vec<Cue>>,
    #[serde(default)]
    pub caption_margin_v: Option<u32>,
    #[serde(default)]
    pub caption_font_size: Option<u32>,
    #[serde(default)]
    pub evidence_dir: Option<String>,
}

fn default_lufs() -> f64 {
    -14.0
}

fn default_lufs_tol() -> f64 {
    1.5
}

fn default_true_peak() -> f64 {
    -1.0
}

fn default_max_drift_ms() -> f64 {
    40.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QcFinding {
    pub finding_id: String,
    pub kind: String,
    pub at_us: u64,
    pub duration_us: u64,
    pub severity: String,
    pub detail: String,
    pub evidence: Option<QcEvidence>,
    pub resolution: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QcReport {
    pub ok: bool,
    pub ready_for_delivery: bool,
    pub path: String,
    pub duration_us: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub loudness: Option<LoudnessStats>,
    pub sync_offset_ms: Option<f64>,
    pub findings: Vec<QcFinding>,
    pub checks_run: Vec<String>,
}

pub fn run_delivery_check(
    ffmpeg: &Path,
    ffprobe: &Path,
    request: &QcRequest,
) -> EngineResult<QcReport> {
    let path = Path::new(&request.path);
    if !file_exists_file(path) {
        return Err(EngineError::new(
            "source_missing",
            format!("QC target does not exist: {}", path.display()),
        ));
    }
    let probe = probe::probe(ffprobe, path)?;
    let (findings, checks_run, loudness, sync_offset_ms) =
        run_all_scans(ffmpeg, ffprobe, path, &probe, request)?;
    let ok = !findings.iter().any(|f| f.severity == "block");
    let width = probe.video.as_ref().map(|v| v.width);
    let height = probe.video.as_ref().map(|v| v.height);
    Ok(build_report(
        ok,
        path,
        probe.duration_us,
        width,
        height,
        loudness,
        sync_offset_ms,
        findings,
        checks_run,
    ))
}

type ScanOutput = (
    Vec<QcFinding>,
    Vec<String>,
    Option<LoudnessStats>,
    Option<f64>,
);

fn run_all_scans(
    ffmpeg: &Path,
    ffprobe: &Path,
    path: &Path,
    probe: &probe::ProbeReport,
    request: &QcRequest,
) -> EngineResult<ScanOutput> {
    let (dur, has_v, has_a) = (
        probe.duration_us,
        probe.video.is_some(),
        probe.audio.is_some(),
    );
    let (width, height) = (
        probe.video.as_ref().map(|v| v.width),
        probe.video.as_ref().map(|v| v.height),
    );
    let (mut findings, mut checks_run) = (Vec::new(), Vec::new());
    let sync = scans::scan_sync(
        ffmpeg,
        ffprobe,
        path,
        probe,
        request,
        &mut findings,
        &mut checks_run,
    );
    if has_v {
        scans::scan_video(ffmpeg, path, dur, &mut findings, &mut checks_run)?;
    }
    let loudness = has_a
        .then(|| scans::scan_audio(ffmpeg, path, dur, request, &mut findings, &mut checks_run))
        .transpose()?;
    scans::scan_safe_zone(width, height, request, &mut findings, &mut checks_run);
    attach_evidence(
        ffmpeg,
        path,
        dur,
        has_v,
        has_a,
        request.evidence_dir.as_deref(),
        &mut findings,
    );
    Ok((findings, checks_run, loudness, sync))
}

#[allow(clippy::too_many_arguments)]
fn build_report(
    ok: bool,
    path: &Path,
    duration_us: u64,
    width: Option<u32>,
    height: Option<u32>,
    loudness: Option<LoudnessStats>,
    sync_offset_ms: Option<f64>,
    findings: Vec<QcFinding>,
    checks_run: Vec<String>,
) -> QcReport {
    QcReport {
        ok,
        ready_for_delivery: ok,
        path: path.display().to_string(),
        duration_us,
        width,
        height,
        loudness,
        sync_offset_ms,
        findings,
        checks_run,
    }
}

#[allow(clippy::too_many_arguments)]
fn attach_evidence(
    ffmpeg: &Path,
    path: &Path,
    duration_us: u64,
    has_video: bool,
    has_audio: bool,
    evidence_dir: Option<&str>,
    findings: &mut [QcFinding],
) {
    let Some(dir_str) = evidence_dir else {
        return;
    };
    let dir = Path::new(dir_str);
    for (idx, finding) in findings.iter_mut().take(MAX_EVIDENCE_WINDOWS).enumerate() {
        finding.evidence = Some(evidence::extract_evidence(
            ffmpeg,
            path,
            dir,
            idx,
            finding.at_us,
            duration_us,
            has_video,
            has_audio,
        ));
    }
}

pub(super) fn push_finding(
    findings: &mut Vec<QcFinding>,
    kind: &str,
    at_us: u64,
    duration_us: u64,
    severity: &str,
    detail: String,
) {
    let idx = findings.len() + 1;
    findings.push(QcFinding {
        finding_id: format!("qc_{idx:03}"),
        kind: kind.to_string(),
        at_us,
        duration_us,
        severity: severity.to_string(),
        detail,
        evidence: None,
        resolution: "pending".to_string(),
    });
}
