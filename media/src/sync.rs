//! Multi-camera / screen-recording audio waveform alignment using two-stage
//! zero-dependency normalized cross-correlation (coarse RMS envelope + fine PCM).

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult, invalid};
use crate::proc::{file_exists_file, run_capture_bytes};

const SAMPLE_RATE: usize = 8_000;
const HOP_SAMPLES: usize = 80; // 10 ms per envelope frame
const ENV_WIN_SAMPLES: usize = 160; // 20 ms RMS window
const DEFAULT_MAX_OFFSET_MS: u64 = 15_000;
const DEFAULT_MAX_WINDOW_S: u64 = 60;
const SYNC_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_PCM_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncMulticamRequest {
    pub reference_path: String,
    pub targets: Vec<String>,
    #[serde(default)]
    pub max_offset_ms: Option<u64>,
    #[serde(default)]
    pub max_window_s: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignmentResult {
    pub path: String,
    /// `ref_event_us - target_event_us`. Positive means target started later
    /// than the reference (place target at `timeline_in_us = offset_us`).
    pub offset_us: i64,
    pub offset_ms: f64,
    pub confidence: f64,
    pub peak_to_noise: f64,
    pub method: String,
    pub suggested_timeline_in_us: u64,
    pub suggested_source_in_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncMulticamReport {
    pub reference_path: String,
    pub alignments: Vec<AlignmentResult>,
}

pub fn sync_multicam(
    ffmpeg: &Path,
    request: &SyncMulticamRequest,
) -> EngineResult<SyncMulticamReport> {
    if request.targets.is_empty() || request.targets.len() > 16 {
        return Err(invalid(
            "invalid_sync_request",
            "targets must contain 1..=16 paths",
        ));
    }
    let max_offset_ms = request
        .max_offset_ms
        .unwrap_or(DEFAULT_MAX_OFFSET_MS)
        .clamp(100, 60_000);
    let max_window_s = request
        .max_window_s
        .unwrap_or(DEFAULT_MAX_WINDOW_S)
        .clamp(2, 300);
    let ref_pcm = extract_pcm_8k(ffmpeg, Path::new(&request.reference_path), max_window_s)?;
    let mut alignments = Vec::new();
    for target in &request.targets {
        let tgt_pcm = extract_pcm_8k(ffmpeg, Path::new(target), max_window_s)?;
        alignments.push(align_pcm(target, &ref_pcm, &tgt_pcm, max_offset_ms));
    }
    Ok(SyncMulticamReport {
        reference_path: request.reference_path.clone(),
        alignments,
    })
}

pub fn measure_offset(
    ffmpeg: &Path,
    reference_path: &Path,
    target_path: &Path,
    max_offset_ms: u64,
    max_window_s: u64,
) -> EngineResult<AlignmentResult> {
    let ref_pcm = extract_pcm_8k(ffmpeg, reference_path, max_window_s)?;
    let tgt_pcm = extract_pcm_8k(ffmpeg, target_path, max_window_s)?;
    Ok(align_pcm(
        &target_path.display().to_string(),
        &ref_pcm,
        &tgt_pcm,
        max_offset_ms,
    ))
}

fn extract_pcm_8k(ffmpeg: &Path, path: &Path, max_window_s: u64) -> EngineResult<Vec<f32>> {
    if !file_exists_file(path) {
        return Err(EngineError::new(
            "source_missing",
            format!("audio sync source missing: {}", path.display()),
        ));
    }
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-t".to_string(),
        max_window_s.to_string(),
        "-i".to_string(),
        path.display().to_string(),
        "-vn".to_string(),
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        SAMPLE_RATE.to_string(),
        "-f".to_string(),
        "s16le".to_string(),
        "pipe:1".to_string(),
    ];
    let captured = run_capture_bytes(ffmpeg, &args, SYNC_TIMEOUT, MAX_PCM_BYTES)?;
    if !captured.success() || captured.stdout.len() < 320 {
        return Err(EngineError::new(
            "sync_failed",
            format!(
                "failed to decode audio for sync {}: {}",
                path.display(),
                captured.tail(200)
            ),
        ));
    }
    Ok(decode_s16le(&captured.stdout))
}

fn decode_s16le(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0)
        .collect()
}

fn rms_envelope(pcm: &[f32]) -> Vec<f32> {
    if pcm.len() < ENV_WIN_SAMPLES {
        return Vec::new();
    }
    let mut env = Vec::new();
    let mut start = 0usize;
    while start + ENV_WIN_SAMPLES <= pcm.len() {
        let slice = &pcm[start..start + ENV_WIN_SAMPLES];
        let sum_sq: f32 = slice.iter().map(|s| s * s).sum();
        env.push((sum_sq / ENV_WIN_SAMPLES as f32).sqrt());
        start += HOP_SAMPLES;
    }
    env
}

pub fn align_pcm(
    path: &str,
    ref_pcm: &[f32],
    tgt_pcm: &[f32],
    max_offset_ms: u64,
) -> AlignmentResult {
    let ref_env = rms_envelope(ref_pcm);
    let tgt_env = rms_envelope(tgt_pcm);
    let max_lag_frames = (max_offset_ms / 10) as isize;
    let (coarse_lag, coarse_ncc, p2n) = best_envelope_lag(&ref_env, &tgt_env, max_lag_frames);
    let coarse_samples = coarse_lag * HOP_SAMPLES as isize;
    let (fine_lag, fine_ncc) = refine_pcm_lag(ref_pcm, tgt_pcm, coarse_samples);
    let (offset_samples, confidence, method) = if fine_ncc >= 0.25 {
        (fine_lag, fine_ncc.clamp(0.0, 1.0), "fine_pcm_ncc")
    } else {
        (coarse_samples, coarse_ncc.clamp(0.0, 1.0), "coarse_rms_ncc")
    };
    let offset_us = ((offset_samples as f64) * 1_000_000.0 / SAMPLE_RATE as f64).round() as i64;
    let (timeline_in, source_in) = if offset_us >= 0 {
        (offset_us as u64, 0u64)
    } else {
        (0u64, offset_us.unsigned_abs())
    };
    AlignmentResult {
        path: path.to_string(),
        offset_us,
        offset_ms: (offset_us as f64) / 1000.0,
        confidence,
        peak_to_noise: p2n,
        method: method.to_string(),
        suggested_timeline_in_us: timeline_in,
        suggested_source_in_us: source_in,
    }
}

/// Positive lag `k` aligns `ref[i]` with `tgt[i - k]`, meaning an event at
/// `t_ref` appears at `t_tgt = t_ref - k` (`offset = t_ref - t_tgt = k`).
fn best_envelope_lag(ref_env: &[f32], tgt_env: &[f32], max_lag: isize) -> (isize, f64, f64) {
    let ref_len = ref_env.len() as isize;
    let tgt_len = tgt_env.len() as isize;
    let min_overlap = 20.min(ref_len.min(tgt_len)).max(1);
    let mut best_lag = 0isize;
    let mut best_score = f64::NEG_INFINITY;
    let mut sum_abs = 0.0f64;
    let mut count = 0usize;
    for lag in -max_lag..=max_lag {
        let r_start = lag.max(0);
        let r_end = ref_len.min(tgt_len + lag);
        let overlap = r_end - r_start;
        if overlap < min_overlap {
            continue;
        }
        let t_start = r_start - lag;
        let score = ncc_slice(
            &ref_env[r_start as usize..r_end as usize],
            &tgt_env[t_start as usize..(t_start + overlap) as usize],
        );
        sum_abs += score.abs();
        count += 1;
        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }
    let avg_noise = (sum_abs / count.max(1) as f64).max(1e-6);
    let peak = best_score.max(0.0);
    (best_lag, peak, peak / avg_noise)
}

fn refine_pcm_lag(ref_pcm: &[f32], tgt_pcm: &[f32], coarse: isize) -> (isize, f64) {
    let window = (SAMPLE_RATE * 2).min(ref_pcm.len());
    if window < 400 || tgt_pcm.len() < 400 {
        return (coarse, 0.0);
    }
    let win_start = highest_energy_window(ref_pcm, window);
    let search_half = (SAMPLE_RATE as isize * 40) / 1000; // ±40 ms
    let mut best_lag = coarse;
    let mut best = 0.0f64;
    let mut lag = coarse - search_half;
    while lag <= coarse + search_half {
        let score = pcm_abs_ncc(ref_pcm, tgt_pcm, win_start, window, lag);
        if score > best {
            best = score;
            best_lag = lag;
        }
        lag += 4;
    }
    let center = best_lag;
    for exact in (center - 4)..=(center + 4) {
        let score = pcm_abs_ncc(ref_pcm, tgt_pcm, win_start, window, exact);
        if score > best {
            best = score;
            best_lag = exact;
        }
    }
    (best_lag, best)
}

fn highest_energy_window(pcm: &[f32], window: usize) -> usize {
    if pcm.len() <= window {
        return 0;
    }
    let step = SAMPLE_RATE / 4;
    let mut best_start = 0usize;
    let mut best_energy = -1.0f64;
    let mut start = 0usize;
    while start + window <= pcm.len() {
        let energy: f64 = pcm[start..start + window]
            .iter()
            .step_by(8)
            .map(|s| (*s as f64) * (*s as f64))
            .sum();
        if energy > best_energy {
            best_energy = energy;
            best_start = start;
        }
        start += step;
    }
    best_start
}

fn pcm_abs_ncc(
    ref_pcm: &[f32],
    tgt_pcm: &[f32],
    ref_win_start: usize,
    ref_win_len: usize,
    lag: isize,
) -> f64 {
    let r_start = (ref_win_start as isize).max(lag).max(0);
    let r_end = ((ref_win_start + ref_win_len) as isize)
        .min(ref_pcm.len() as isize)
        .min(tgt_pcm.len() as isize + lag);
    if r_end - r_start < 400 {
        return 0.0;
    }
    let t_start = r_start - lag;
    let len = (r_end - r_start) as usize;
    ncc_slice(
        &ref_pcm[r_start as usize..r_start as usize + len],
        &tgt_pcm[t_start as usize..t_start as usize + len],
    )
    .abs()
}

fn ncc_slice(a: &[f32], b: &[f32]) -> f64 {
    let n = a.len().min(b.len());
    if n == 0 {
        return 0.0;
    }
    let mean_a: f64 = a[..n].iter().map(|v| *v as f64).sum::<f64>() / n as f64;
    let mean_b: f64 = b[..n].iter().map(|v| *v as f64).sum::<f64>() / n as f64;
    let mut num = 0.0f64;
    let mut den_a = 0.0f64;
    let mut den_b = 0.0f64;
    for i in 0..n {
        let da = a[i] as f64 - mean_a;
        let db = b[i] as f64 - mean_b;
        num += da * db;
        den_a += da * da;
        den_b += db * db;
    }
    let denom = (den_a * den_b).sqrt();
    if denom < 1e-12 { 0.0 } else { num / denom }
}
