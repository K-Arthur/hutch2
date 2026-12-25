//! Contact sheet extraction and short audio peak stats for flagged QC times.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::proc::run_capture;

use super::detectors::{AudioPeakStats, measure_astats_window};

const SHEET_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QcEvidence {
    pub contact_sheet: Option<String>,
    pub frame_timestamps_us: Vec<u64>,
    pub audio_stats: Option<AudioPeakStats>,
}

#[allow(clippy::too_many_arguments)]
pub fn extract_evidence(
    ffmpeg: &Path,
    path: &Path,
    evidence_dir: &Path,
    index: usize,
    at_us: u64,
    duration_us: u64,
    has_video: bool,
    has_audio: bool,
) -> QcEvidence {
    let _ = fs::create_dir_all(evidence_dir);
    let max_ts = duration_us.saturating_sub(35_000);
    let t0 = at_us.saturating_sub(150_000).min(max_ts);
    let t1 = at_us.min(max_ts);
    let t2 = at_us.saturating_add(150_000).min(max_ts);
    let frame_timestamps_us = vec![t0, t1, t2];
    let contact_sheet = if has_video {
        build_contact_sheet(ffmpeg, path, evidence_dir, index, &frame_timestamps_us)
    } else {
        None
    };
    let audio_stats = if has_audio {
        let win_start = at_us.saturating_sub(500_000);
        let win_dur = 1_000_000u64.min(duration_us.saturating_sub(win_start).max(100_000));
        measure_astats_window(ffmpeg, path, Some(win_start), Some(win_dur)).ok()
    } else {
        None
    };
    QcEvidence {
        contact_sheet,
        frame_timestamps_us,
        audio_stats,
    }
}

fn build_contact_sheet(
    ffmpeg: &Path,
    path: &Path,
    evidence_dir: &Path,
    index: usize,
    timestamps: &[u64],
) -> Option<String> {
    let output = evidence_dir.join(format!("contact-{index}.png"));
    let mut args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-y".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
    ];
    for ts in timestamps {
        args.extend([
            "-protocol_whitelist".to_string(),
            "file".to_string(),
            "-ss".to_string(),
            format!("{:.6}", *ts as f64 / 1_000_000.0),
            "-i".to_string(),
            path.display().to_string(),
        ]);
    }
    args.extend([
        "-filter_complex".to_string(),
        "[0:v]scale=320:-2,setsar=1[f0];[1:v]scale=320:-2,setsar=1[f1];[2:v]scale=320:-2,setsar=1[f2];[f0][f1][f2]hstack=inputs=3[out]".to_string(),
        "-map".to_string(),
        "[out]".to_string(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-c:v".to_string(),
        "png".to_string(),
        output.display().to_string(),
    ]);
    let captured = run_capture(ffmpeg, &args, SHEET_TIMEOUT).ok()?;
    let ok = captured.status == Some(0)
        && output
            .metadata()
            .map(|m| m.is_file() && m.len() > 64)
            .unwrap_or(false);
    ok.then(|| output.display().to_string())
}
