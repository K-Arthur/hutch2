//! Media analysis: silencedetect, scene boundaries and word-level transcripts.

mod whisper;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::captions::Word;
use crate::error::{EngineError, EngineResult};
use crate::probe::{self, ProbeReport};
use crate::proc::run_capture;

pub use whisper::{Transcript, WhisperRequest, normalize_words, parse_words_value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Silence {
    pub start_us: u64,
    pub end_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnalyzeRequest {
    pub path: String,
    #[serde(default = "default_silence_db")]
    pub silence_db: f64,
    #[serde(default = "default_min_silence_ms")]
    pub min_silence_ms: u64,
    #[serde(default = "default_scene_threshold")]
    pub scene_threshold: f64,
    #[serde(default)]
    pub words: Option<Vec<Word>>,
    #[serde(default)]
    pub whisper: Option<WhisperRequest>,
    #[serde(default)]
    pub scenes: Option<bool>,
    #[serde(default)]
    pub temp_dir: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

fn default_silence_db() -> f64 {
    -35.0
}

fn default_min_silence_ms() -> u64 {
    300
}

fn default_scene_threshold() -> f64 {
    0.3
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyzeReport {
    pub probe: ProbeReport,
    pub silences: Vec<Silence>,
    pub scenes: Vec<u64>,
    pub transcript: Transcript,
}

pub fn analyze(
    ffmpeg: &Path,
    ffprobe: &Path,
    request: &AnalyzeRequest,
) -> EngineResult<AnalyzeReport> {
    validate_request(request)?;
    let path = Path::new(&request.path);
    let probe = probe::probe(ffprobe, path)?;
    let timeout = Duration::from_millis(request.timeout_ms.unwrap_or(60_000).clamp(1_000, 300_000));
    let silences = if probe.audio.is_some() {
        detect_silences(
            ffmpeg,
            path,
            request.silence_db,
            request.min_silence_ms,
            probe.duration_us,
            timeout,
        )?
    } else {
        Vec::new()
    };
    let scenes = if probe.video.is_some() && request.scenes != Some(false) {
        detect_scenes(ffmpeg, path, request.scene_threshold, timeout)?
            .into_iter()
            .filter(|at| *at > 0 && *at < probe.duration_us)
            .collect()
    } else {
        Vec::new()
    };
    let transcript = whisper::transcript(request, ffmpeg, path)?;
    Ok(AnalyzeReport {
        probe,
        silences,
        scenes,
        transcript,
    })
}

fn validate_request(request: &AnalyzeRequest) -> EngineResult<()> {
    if !request.silence_db.is_finite() || !(-80.0..0.0).contains(&request.silence_db) {
        return Err(EngineError::new(
            "invalid_analysis_request",
            "silence_db must be between -80 and 0",
        ));
    }
    if !request.scene_threshold.is_finite() || !(0.01..=1.0).contains(&request.scene_threshold) {
        return Err(EngineError::new(
            "invalid_analysis_request",
            "scene_threshold must be between 0.01 and 1.0",
        ));
    }
    if !(10..=10_000).contains(&request.min_silence_ms) {
        return Err(EngineError::new(
            "invalid_analysis_request",
            "min_silence_ms must be between 10 and 10000",
        ));
    }
    Ok(())
}

pub fn detect_silences(
    ffmpeg: &Path,
    path: &Path,
    noise_db: f64,
    min_silence_ms: u64,
    duration_us: u64,
    timeout: Duration,
) -> EngineResult<Vec<Silence>> {
    let filter = format!(
        "silencedetect=noise={:.1}dB:d={:.3}",
        noise_db,
        min_silence_ms as f64 / 1000.0
    );
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        path.display().to_string(),
        "-vn".to_string(),
        "-af".to_string(),
        filter,
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, timeout)?;
    if captured.timed_out || captured.status != Some(0) {
        return Err(EngineError::new(
            "silence_detection_failed",
            format!("silencedetect failed: {}", captured.tail(400)),
        ));
    }
    Ok(parse_silences(&captured.stderr, duration_us))
}

fn parse_silences(stderr: &str, duration_us: u64) -> Vec<Silence> {
    let mut out = Vec::new();
    let mut pending: Option<u64> = None;
    for line in stderr.lines() {
        if let Some(start) = marker_us(line, "silence_start:") {
            pending = Some(start.min(duration_us));
        }
        if let Some(end) = marker_us(line, "silence_end:")
            && let Some(start) = pending.take()
        {
            let clamped_end = end.min(duration_us).max(start);
            if clamped_end > start {
                out.push(Silence {
                    start_us: start,
                    end_us: clamped_end,
                });
            }
        }
    }
    if let Some(start) = pending
        && duration_us > start
    {
        out.push(Silence {
            start_us: start,
            end_us: duration_us,
        });
    }
    out
}

fn marker_us(line: &str, marker: &str) -> Option<u64> {
    let offset = line.find(marker)?;
    let rest = line[offset + marker.len()..].trim_start();
    let token = rest
        .split(|ch: char| ch.is_whitespace() || ch == '|')
        .next()?;
    let seconds: f64 = token.parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some((seconds * 1_000_000.0).round() as u64)
}

pub fn detect_scenes(
    ffmpeg: &Path,
    path: &Path,
    threshold: f64,
    timeout: Duration,
) -> EngineResult<Vec<u64>> {
    let filter = format!("select='gt(scene,{threshold})',showinfo");
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        path.display().to_string(),
        "-an".to_string(),
        "-vf".to_string(),
        filter,
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, timeout)?;
    if captured.timed_out || captured.status != Some(0) {
        return Err(EngineError::new(
            "scene_detection_failed",
            format!("scene detection failed: {}", captured.tail(400)),
        ));
    }
    let mut times = std::collections::BTreeSet::new();
    for line in captured.stderr.lines() {
        if !line.contains("pts_time:") {
            continue;
        }
        if let Some(us) = marker_us(line, "pts_time:") {
            times.insert(us);
        }
    }
    Ok(times.into_iter().collect())
}

pub struct UniqueDir {
    pub path: PathBuf,
}

impl UniqueDir {
    pub fn create(root: &Path, prefix: &str) -> EngineResult<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = root.join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).map_err(|error| {
            EngineError::new(
                "temp_dir_failed",
                format!("cannot create {}: {error}", path.display()),
            )
        })?;
        Ok(Self { path })
    }
}

impl Drop for UniqueDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
