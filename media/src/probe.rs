//! ffprobe inspection: bounded structured metadata in integer microseconds.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{EngineError, EngineResult};
use crate::proc::{file_exists_file, run_capture};

pub use crate::probe_timing::{StreamTiming, detect_packet_vfr, probe_stream_timing};

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeReport {
    pub path: String,
    pub format_name: String,
    pub duration_us: u64,
    pub size_bytes: u64,
    pub bit_rate: u64,
    pub aspect_ratio: String,
    pub vfr: bool,
    pub video: Option<VideoInfo>,
    pub audio: Option<AudioInfo>,
    pub streams: Vec<StreamSummary>,
    pub codecs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: String,
    pub fps_value: f64,
    pub pix_fmt: Option<String>,
    /// True when the stream carries HDR transfer metadata (PQ/HLG) or a
    /// wide-gamut 10-bit+ pixel format; the transcode path tonemaps it to SDR.
    #[serde(default)]
    pub hdr: bool,
    pub duration_us: Option<u64>,
    pub frame_count: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioInfo {
    pub codec: String,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub duration_us: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSummary {
    pub index: u64,
    pub kind: String,
    pub codec: Option<String>,
    pub duration_us: Option<u64>,
}

pub fn probe(ffprobe: &Path, path: &Path) -> EngineResult<ProbeReport> {
    if !file_exists_file(path) {
        return Err(EngineError::new(
            "source_missing",
            format!("probe target does not exist: {}", path.display()),
        ));
    }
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
    if captured.timed_out {
        return Err(EngineError::new(
            "engine_timeout",
            format!("ffprobe timed out on {}", path.display()),
        ));
    }
    if !captured.success() {
        return Err(EngineError::new(
            "unsupported_media",
            format!(
                "corrupt or unsupported media {}: {}",
                path.display(),
                captured.tail(240)
            ),
        ));
    }
    let value: Value = serde_json::from_str(&captured.stdout).map_err(|error| {
        EngineError::new("probe_failed", format!("invalid ffprobe json: {error}"))
    })?;
    let mut report = parse_probe(path, &value)?;
    if !report.vfr && report.video.is_some() && detect_packet_vfr(ffprobe, path).unwrap_or(false) {
        report.vfr = true;
    }
    Ok(report)
}

pub fn parse_probe(path: &Path, value: &Value) -> EngineResult<ProbeReport> {
    let format = value
        .get("format")
        .ok_or_else(|| EngineError::new("probe_failed", "ffprobe result has no format"))?;
    let streams = value
        .get("streams")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let collected = collect_streams(streams);
    let format_duration = format
        .get("duration")
        .and_then(Value::as_str)
        .and_then(seconds_to_us)
        .unwrap_or(0);
    let duration_us = if format_duration > 0 {
        format_duration
    } else {
        collected.max_stream_duration
    };
    let video_stream = streams
        .iter()
        .find(|stream| text_field(stream, "codec_type").as_deref() == Some("video"));
    let aspect_ratio = aspect_ratio(video_stream, collected.video.as_ref());
    let vfr = detect_vfr(video_stream);
    if collected.video.is_none() && collected.audio.is_none() {
        return Err(EngineError::new(
            "unsupported_media",
            format!("{} has no audio or video streams", path.display()),
        ));
    }
    Ok(ProbeReport {
        path: path.display().to_string(),
        format_name: text_field(format, "format_name").unwrap_or_default(),
        duration_us,
        size_bytes: numeric_field(format, "size"),
        bit_rate: numeric_field(format, "bit_rate"),
        aspect_ratio,
        vfr,
        video: collected.video,
        audio: collected.audio,
        streams: collected.summaries,
        codecs: collected.codecs.into_iter().collect(),
    })
}

struct Collected {
    summaries: Vec<StreamSummary>,
    video: Option<VideoInfo>,
    audio: Option<AudioInfo>,
    codecs: BTreeSet<String>,
    max_stream_duration: u64,
}

fn collect_streams(streams: &[Value]) -> Collected {
    let mut collected = Collected {
        summaries: Vec::new(),
        video: None,
        audio: None,
        codecs: BTreeSet::new(),
        max_stream_duration: 0,
    };
    for stream in streams {
        let kind = text_field(stream, "codec_type").unwrap_or_else(|| "other".to_string());
        let codec = text_field(stream, "codec_name");
        if let Some(name) = &codec {
            collected.codecs.insert(name.clone());
        }
        let duration_us = stream
            .get("duration")
            .and_then(Value::as_str)
            .and_then(seconds_to_us);
        if let Some(duration) = duration_us {
            collected.max_stream_duration = collected.max_stream_duration.max(duration);
        }
        collected.summaries.push(StreamSummary {
            index: stream.get("index").and_then(Value::as_u64).unwrap_or(0),
            kind: kind.clone(),
            codec: codec.clone(),
            duration_us,
        });
        if kind == "video" && collected.video.is_none() {
            collected.video = Some(parse_video_stream(stream, codec.as_deref(), duration_us));
        }
        if kind == "audio" && collected.audio.is_none() {
            collected.audio = Some(parse_audio_stream(stream, codec.as_deref(), duration_us));
        }
    }
    collected
}

fn parse_video_stream(stream: &Value, codec: Option<&str>, duration_us: Option<u64>) -> VideoInfo {
    let fps = text_field(stream, "avg_frame_rate")
        .filter(|text| text != "0/0")
        .or_else(|| text_field(stream, "r_frame_rate"))
        .unwrap_or_else(|| "0/1".to_string());
    let pix_fmt = text_field(stream, "pix_fmt");
    let hdr = is_hdr_stream(stream, pix_fmt.as_deref());
    VideoInfo {
        codec: codec.unwrap_or_default().to_string(),
        width: stream.get("width").and_then(Value::as_u64).unwrap_or(0) as u32,
        height: stream.get("height").and_then(Value::as_u64).unwrap_or(0) as u32,
        fps: fps.clone(),
        fps_value: parse_rational(&fps).unwrap_or(0.0),
        pix_fmt,
        hdr,
        duration_us,
        frame_count: stream
            .get("nb_frames")
            .and_then(Value::as_str)
            .and_then(|text| text.parse::<u64>().ok()),
    }
}

fn is_hdr_stream(stream: &Value, pix_fmt: Option<&str>) -> bool {
    let transfer = text_field(stream, "color_transfer").unwrap_or_default();
    if matches!(transfer.as_str(), "smpte2084" | "arib-std-b67") {
        return true;
    }
    let primaries = text_field(stream, "color_primaries").unwrap_or_default();
    primaries == "bt2020" && pix_fmt.is_some_and(exceeds_8_bit)
}

fn exceeds_8_bit(pix_fmt: &str) -> bool {
    [
        "10", "12", "14", "16", "p010", "p016", "p210", "p410", "p416",
    ]
    .iter()
    .any(|marker| pix_fmt.contains(marker))
}

fn parse_audio_stream(stream: &Value, codec: Option<&str>, duration_us: Option<u64>) -> AudioInfo {
    AudioInfo {
        codec: codec.unwrap_or_default().to_string(),
        sample_rate: stream
            .get("sample_rate")
            .and_then(Value::as_str)
            .and_then(|text| text.parse::<u32>().ok()),
        channels: stream
            .get("channels")
            .and_then(Value::as_u64)
            .map(|n| n as u32),
        duration_us,
    }
}

fn numeric_field(value: &Value, key: &str) -> u64 {
    value
        .get(key)
        .and_then(Value::as_str)
        .and_then(|text| text.parse::<u64>().ok())
        .unwrap_or(0)
}

pub fn keyframes(ffprobe: &Path, path: &Path, timeout: Duration) -> EngineResult<Vec<u64>> {
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-select_streams".to_string(),
        "v:0".to_string(),
        "-skip_frame".to_string(),
        "nokey".to_string(),
        "-show_entries".to_string(),
        "frame=pts_time".to_string(),
        "-of".to_string(),
        "csv=p=0".to_string(),
        path.display().to_string(),
    ];
    let captured = run_capture(ffprobe, &args, timeout)?;
    if !captured.timed_out && captured.status != Some(0) {
        return Err(EngineError::new(
            "probe_failed",
            format!("keyframe probe failed: {}", captured.tail(300)),
        ));
    }
    let mut times = BTreeSet::new();
    for line in captured.stdout.lines() {
        let cleaned = line.trim().trim_end_matches(',');
        if let Some(us) = seconds_to_us(cleaned) {
            times.insert(us);
        }
    }
    Ok(times.into_iter().collect())
}

pub fn aligned_to_keyframe(keys: &[u64], at_us: u64, tolerance_us: u64) -> bool {
    keys.iter().any(|key| key.abs_diff(at_us) <= tolerance_us)
}

pub(crate) fn text_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty() && *text != "N/A" && *text != "unknown")
        .map(str::to_string)
}

pub(crate) fn seconds_to_us(text: &str) -> Option<u64> {
    let seconds: f64 = text.trim().parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some((seconds * 1_000_000.0).round() as u64)
}

pub fn parse_rational(text: &str) -> Option<f64> {
    let (num, den) = text.trim().split_once('/')?;
    let num: f64 = num.parse().ok()?;
    let den: f64 = den.parse().ok()?;
    if den == 0.0 || !num.is_finite() || !den.is_finite() {
        return None;
    }
    Some(num / den)
}

fn aspect_ratio(stream: Option<&Value>, video: Option<&VideoInfo>) -> String {
    if let Some(stream) = stream
        && let Some(display) = text_field(stream, "display_aspect_ratio")
        && display.contains(':')
        && display != "0:1"
    {
        return display;
    }
    let Some(video) = video else {
        return "0:1".to_string();
    };
    if video.width == 0 || video.height == 0 {
        return "0:1".to_string();
    }
    let divisor = gcd(video.width as u64, video.height as u64).max(1);
    format!(
        "{}:{}",
        video.width as u64 / divisor,
        video.height as u64 / divisor
    )
}

fn detect_vfr(stream: Option<&Value>) -> bool {
    let Some(stream) = stream else {
        return false;
    };
    let r = text_field(stream, "r_frame_rate").and_then(|text| parse_rational(&text));
    let avg = text_field(stream, "avg_frame_rate").and_then(|text| parse_rational(&text));
    match (r, avg) {
        (Some(r), Some(avg)) if r > 0.0 && avg > 0.0 => ((r - avg).abs() / r) > 0.01,
        _ => false,
    }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a
}
