//! Hutch-native speech engine boundary. Upstream engines (`sherpa-onnx`) are
//! adapted inside this module; the rest of the host only sees these traits, so
//! an STT or TTS engine can be swapped without leaking upstream quirks.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

#[cfg(feature = "sherpa")]
mod sherpa;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineError {
    pub code: String,
    pub message: String,
}

impl EngineError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for EngineError {}

#[derive(Debug, Clone, PartialEq)]
pub struct PartialTranscript {
    pub text: String,
    pub stability: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FinalTranscript {
    pub text: String,
    pub confidence: f32,
}

/// Cooperative cancellation shared between the host loop and a synthesis call.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn reset(&self) {
        self.cancelled.store(false, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

pub trait SpeechRecognizer: Send {
    fn name(&self) -> &'static str;
    fn reset(&mut self);
    fn accept(&mut self, samples_16k: &[f32]) -> Result<Option<PartialTranscript>, EngineError>;
    fn endpoint(&self) -> bool;
    fn finalize(&mut self) -> Result<Option<FinalTranscript>, EngineError>;
}

/// Shared callback invoked with synthesized PCM chunks as they are produced.
pub type AudioSink = Arc<dyn Fn(&[f32]) + Send + Sync>;

pub trait SpeechSynthesizer: Send {
    fn name(&self) -> &'static str;
    fn sample_rate(&self) -> u32;
    fn synthesize(
        &mut self,
        text: &str,
        cancel: CancelToken,
        on_audio: AudioSink,
    ) -> Result<(), EngineError>;
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub synthetic: bool,
    pub asr_dir: Option<PathBuf>,
    pub tts_dir: Option<PathBuf>,
    pub asr_model: String,
    pub tts_model: String,
    pub voice: Option<String>,
}

pub struct EngineBundle {
    pub engine: String,
    pub recognizer: Box<dyn SpeechRecognizer>,
    pub synthesizer: Box<dyn SpeechSynthesizer>,
}

pub fn load_engines(config: &EngineConfig) -> Result<EngineBundle, EngineError> {
    if config.synthetic {
        return Ok(crate::synthetic::synthetic_engines(config));
    }
    #[cfg(feature = "sherpa")]
    {
        sherpa::load(config)
    }
    #[cfg(not(feature = "sherpa"))]
    {
        Err(EngineError::new(
            "voice_engine_unavailable",
            "hutch-voice was built without the sherpa feature",
        ))
    }
}

/// Recursively finds a file in a model directory whose name matches a predicate.
pub(crate) fn find_model_file(
    dir: &std::path::Path,
    predicate: impl Fn(&str) -> bool,
) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    let mut matches = Vec::new();
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Some(name) = path.file_name().and_then(|name| name.to_str())
                && predicate(name)
            {
                matches.push(path);
            }
        }
    }
    matches.sort();
    matches.into_iter().next()
}
