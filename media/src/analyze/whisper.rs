//! Optional whisper.cpp word-timestamp transcription and JSON parsing.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::captions::{self, Cue, Word};
use crate::error::EngineResult;
use crate::proc::{file_exists_file, run_capture};

use super::{AnalyzeRequest, UniqueDir};

const ANALYZE_TIMEOUT: Duration = Duration::from_secs(90);
const WHISPER_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_WORDS: usize = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transcript {
    pub available: bool,
    pub source: String,
    #[serde(default)]
    pub words: Vec<Word>,
    #[serde(default)]
    pub cues: Vec<Cue>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WhisperRequest {
    pub bin: String,
    pub model: String,
}

pub fn transcript(
    request: &AnalyzeRequest,
    ffmpeg: &Path,
    path: &Path,
) -> EngineResult<Transcript> {
    if let Some(words) = &request.words {
        let cleaned = normalize_words(words.clone());
        return Ok(transcript_from_words(cleaned, "provided"));
    }
    let Some(whisper) = &request.whisper else {
        return Ok(unavailable("none", "whisper_not_configured"));
    };
    if !file_exists_file(Path::new(&whisper.bin)) || !file_exists_file(Path::new(&whisper.model)) {
        return Ok(unavailable("whisper.cpp", "whisper_unavailable"));
    }
    let temp_root = request
        .temp_dir
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let work = UniqueDir::create(&temp_root, "whisper")?;
    if !extract_wav(ffmpeg, path, &work.path.join("audio.wav")) {
        return Ok(unavailable("whisper.cpp", "audio_extract_failed"));
    }
    let words = run_whisper(whisper, &work.path);
    if words.is_empty() {
        return Ok(unavailable("whisper.cpp", "whisper_failed_or_empty"));
    }
    Ok(transcript_from_words(words, "whisper.cpp"))
}

fn unavailable(source: &str, reason: &str) -> Transcript {
    Transcript {
        available: false,
        source: source.to_string(),
        words: Vec::new(),
        cues: Vec::new(),
        reason: Some(reason.to_string()),
    }
}

fn extract_wav(ffmpeg: &Path, input: &Path, wav: &Path) -> bool {
    let args = vec![
        "-hide_banner".to_string(),
        "-nostdin".to_string(),
        "-y".to_string(),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        input.display().to_string(),
        "-vn".to_string(),
        "-ar".to_string(),
        "16000".to_string(),
        "-ac".to_string(),
        "1".to_string(),
        "-c:a".to_string(),
        "pcm_s16le".to_string(),
        wav.display().to_string(),
    ];
    let captured = run_capture(ffmpeg, &args, ANALYZE_TIMEOUT);
    captured
        .map(|run| run.status == Some(0) && !run.timed_out)
        .unwrap_or(false)
}

fn run_whisper(whisper: &WhisperRequest, dir: &Path) -> Vec<Word> {
    let prefix = dir.join("transcript");
    let args = vec![
        "-m".to_string(),
        whisper.model.clone(),
        "-f".to_string(),
        dir.join("audio.wav").display().to_string(),
        "-ojf".to_string(),
        "-of".to_string(),
        prefix.display().to_string(),
        "-np".to_string(),
    ];
    let Ok(run) = run_capture(Path::new(&whisper.bin), &args, WHISPER_TIMEOUT) else {
        return Vec::new();
    };
    if run.timed_out || run.status != Some(0) {
        return Vec::new();
    }
    let text = fs::read_to_string(prefix.with_extension("json")).unwrap_or_default();
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    parse_words_value(&value)
}

fn transcript_from_words(words: Vec<Word>, source: &str) -> Transcript {
    let cues = captions::cues_from_words(&words);
    Transcript {
        available: true,
        source: source.to_string(),
        words,
        cues,
        reason: None,
    }
}

pub fn normalize_words(words: Vec<Word>) -> Vec<Word> {
    let mut out: Vec<Word> = words
        .into_iter()
        .filter_map(|word| {
            let text = word.text.trim().to_string();
            if text.is_empty() {
                return None;
            }
            let end_us = word.end_us.max(word.start_us + 1);
            Some(Word {
                text: text.chars().take(64).collect(),
                start_us: word.start_us,
                end_us,
            })
        })
        .take(MAX_WORDS)
        .collect();
    out.sort_by_key(|word| word.start_us);
    out
}

pub fn parse_words_value(value: &Value) -> Vec<Word> {
    let mut words = Vec::new();
    if let Some(items) = value.as_array() {
        for item in items {
            if let Some(word) = parse_word_item(item) {
                words.push(word);
            }
        }
        return normalize_words(words);
    }
    let Some(segments) = value.get("transcription").and_then(Value::as_array) else {
        return words;
    };
    for segment in segments {
        parse_segment(segment, &mut words);
    }
    normalize_words(words)
}

fn parse_segment(segment: &Value, words: &mut Vec<Word>) {
    if let Some(tokens) = segment.get("tokens").and_then(Value::as_array) {
        parse_tokens(tokens, words);
        return;
    }
    let text = segment.get("text").and_then(Value::as_str).unwrap_or("");
    let pieces: Vec<&str> = text.split_whitespace().collect();
    if pieces.is_empty() {
        return;
    }
    let start = ms_offset(segment, "from").unwrap_or(0);
    let end = ms_offset(segment, "to")
        .unwrap_or(start)
        .max(start + pieces.len() as u64);
    let span = end.saturating_sub(start) / pieces.len() as u64;
    for (index, piece) in pieces.iter().enumerate() {
        let word_start = start + span * index as u64;
        let word_end = if index + 1 == pieces.len() {
            end
        } else {
            word_start + span
        };
        if let Some(word) = make_word(piece, word_start, word_end) {
            words.push(word);
        }
    }
}

fn parse_tokens(tokens: &[Value], words: &mut Vec<Word>) {
    let mut current_text = String::new();
    let mut current_start = 0u64;
    let mut current_end = 0u64;
    for token in tokens {
        let raw = token.get("text").and_then(Value::as_str).unwrap_or("");
        if raw.trim().is_empty() || raw.trim().starts_with("[_") {
            continue;
        }
        let from = ms_offset(token, "from").unwrap_or(0);
        let to = ms_offset(token, "to").unwrap_or(current_end);
        let starts_word = raw.starts_with(' ') || current_text.is_empty();
        if starts_word && !current_text.trim().is_empty() {
            if let Some(word) = make_word(&current_text, current_start, current_end) {
                words.push(word);
            }
            current_text.clear();
        }
        if current_text.is_empty() {
            current_start = from;
        }
        current_end = to;
        current_text.push_str(raw);
    }
    if let Some(word) = make_word(&current_text, current_start, current_end) {
        words.push(word);
    }
}

fn parse_word_item(item: &Value) -> Option<Word> {
    let text = item
        .get("word")
        .or_else(|| item.get("text"))
        .and_then(Value::as_str)?;
    let start_us = item.get("start_us").and_then(Value::as_u64).or_else(|| {
        item.get("start")
            .and_then(Value::as_f64)
            .and_then(seconds_to_us)
    })?;
    let end_us = item
        .get("end_us")
        .and_then(Value::as_u64)
        .or_else(|| {
            item.get("end")
                .and_then(Value::as_f64)
                .and_then(seconds_to_us)
        })
        .unwrap_or(start_us + 1);
    make_word(text, start_us, end_us)
}

fn ms_offset(value: &Value, key: &str) -> Option<u64> {
    value
        .get("offsets")
        .and_then(|offsets| offsets.get(key))
        .and_then(Value::as_u64)
        .map(|ms| ms.saturating_mul(1_000))
}

fn seconds_to_us(seconds: f64) -> Option<u64> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some((seconds * 1_000_000.0).round() as u64)
}

fn make_word(text: &str, start_us: u64, end_us: u64) -> Option<Word> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(Word {
        text: trimmed.chars().take(64).collect(),
        start_us,
        end_us: end_us.max(start_us + 1),
    })
}
