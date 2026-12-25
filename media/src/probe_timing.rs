//! Stream timing and packet-level VFR detection split from `probe.rs`.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{EngineError, EngineResult};
use crate::proc::run_capture;

use crate::probe::{seconds_to_us, text_field};

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamTiming {
    pub video_start_us: Option<i64>,
    pub audio_start_us: Option<i64>,
    pub video_duration_us: Option<u64>,
    pub audio_duration_us: Option<u64>,
    pub container_duration_us: u64,
}

pub fn probe_stream_timing(ffprobe: &Path, path: &Path) -> EngineResult<StreamTiming> {
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-print_format".to_string(),
        "json".to_string(),
        "-show_format".to_string(),
        "-show_streams".to_string(),
        path.display().to_string(),
    ];
    let captured = run_capture(ffprobe, &args, PROBE_TIMEOUT)?;
    if !captured.success() {
        return Err(EngineError::new(
            "probe_failed",
            format!("ffprobe timing failed: {}", captured.tail(300)),
        ));
    }
    let value: Value = serde_json::from_str(&captured.stdout)
        .map_err(|err| EngineError::new("probe_failed", format!("invalid json: {err}")))?;
    Ok(parse_stream_timing(&value))
}

fn parse_stream_timing(value: &Value) -> StreamTiming {
    let streams = value
        .get("streams")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut timing = StreamTiming {
        video_start_us: None,
        audio_start_us: None,
        video_duration_us: None,
        audio_duration_us: None,
        container_duration_us: value
            .get("format")
            .and_then(|f| f.get("duration"))
            .and_then(Value::as_str)
            .and_then(seconds_to_us)
            .unwrap_or(0),
    };
    for stream in streams {
        let kind = text_field(stream, "codec_type").unwrap_or_default();
        let start = text_field(stream, "start_time").and_then(|t| signed_seconds_to_us(&t));
        let dur = text_field(stream, "duration").and_then(|t| seconds_to_us(&t));
        if kind == "video" && timing.video_start_us.is_none() {
            timing.video_start_us = start;
            timing.video_duration_us = dur;
        } else if kind == "audio" && timing.audio_start_us.is_none() {
            timing.audio_start_us = start;
            timing.audio_duration_us = dur;
        }
    }
    timing
}

pub fn detect_packet_vfr(ffprobe: &Path, path: &Path) -> EngineResult<bool> {
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-select_streams".to_string(),
        "v:0".to_string(),
        "-read_intervals".to_string(),
        "%+3".to_string(),
        "-show_entries".to_string(),
        "packet=pts_time,duration_time".to_string(),
        "-of".to_string(),
        "csv=p=0".to_string(),
        path.display().to_string(),
    ];
    let captured = run_capture(ffprobe, &args, PROBE_TIMEOUT)?;
    if !captured.success() {
        return Ok(false);
    }
    Ok(deltas_indicate_vfr(&captured.stdout))
}

fn deltas_indicate_vfr(csv: &str) -> bool {
    let mut pts: Vec<f64> = csv
        .lines()
        .take(120)
        .filter_map(|line| line.split(',').next()?.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .collect();
    pts.sort_by(f64::total_cmp);
    let mut deltas: Vec<f64> = pts
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0.0005 && *d < 1.0)
        .collect();
    if deltas.len() < 4 {
        return false;
    }
    deltas.sort_by(f64::total_cmp);
    let median = deltas[deltas.len() / 2];
    let min = deltas[0];
    let max = *deltas.last().unwrap_or(&median);
    median > 0.0 && ((max - min) / median) > 0.08
}

fn signed_seconds_to_us(text: &str) -> Option<i64> {
    let seconds: f64 = text.trim().parse().ok()?;
    if !seconds.is_finite() {
        return None;
    }
    Some((seconds * 1_000_000.0).round() as i64)
}
