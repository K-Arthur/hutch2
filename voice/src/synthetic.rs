//! Deterministic synthetic engine used only when explicitly enabled
//! (`--synthetic` / `HUTCH_VOICE_SYNTHETIC=1`). It implements the same
//! Hutch-native traits and playback queue as the real adapters so headless
//! daemon smoke tests exercise chunking, epochs, barge-in and teardown without
//! audio hardware or speech models.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::audio::{
    AudioDeviceInfo, AudioError, AudioIo, DeviceList, InputBlock, PlaybackNotice, PlaybackQueue,
    RenderTap,
};
use crate::engine::{
    AudioSink, CancelToken, EngineBundle, EngineConfig, EngineError, FinalTranscript,
    PartialTranscript, SpeechRecognizer, SpeechSynthesizer,
};

pub const SYNTHETIC_SAMPLE_RATE: u32 = 24_000;

pub struct SyntheticRecognizer;

impl SpeechRecognizer for SyntheticRecognizer {
    fn name(&self) -> &'static str {
        "synthetic-stt"
    }

    fn reset(&mut self) {}

    fn accept(&mut self, _samples_16k: &[f32]) -> Result<Option<PartialTranscript>, EngineError> {
        Ok(None)
    }

    fn endpoint(&self) -> bool {
        false
    }

    fn finalize(&mut self) -> Result<Option<FinalTranscript>, EngineError> {
        Ok(None)
    }
}

pub struct SyntheticSynthesizer {
    step: Duration,
}

impl SyntheticSynthesizer {
    pub fn new() -> Self {
        let step_ms = std::env::var("HUTCH_VOICE_SYNTHETIC_TTS_STEP_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        Self {
            step: Duration::from_millis(step_ms),
        }
    }
}

impl Default for SyntheticSynthesizer {
    fn default() -> Self {
        Self::new()
    }
}

impl SpeechSynthesizer for SyntheticSynthesizer {
    fn name(&self) -> &'static str {
        "synthetic-tts"
    }

    fn sample_rate(&self) -> u32 {
        SYNTHETIC_SAMPLE_RATE
    }

    fn synthesize(
        &mut self,
        text: &str,
        cancel: CancelToken,
        on_audio: AudioSink,
    ) -> Result<(), EngineError> {
        let duration_ms = (text.chars().count() as u64 * 42).clamp(90, 4_000);
        let total = (SYNTHETIC_SAMPLE_RATE as u64 * duration_ms / 1_000) as usize;
        let freq = 196.0_f32;
        let step = std::f32::consts::TAU * freq / SYNTHETIC_SAMPLE_RATE as f32;
        let mut written = 0usize;
        while written < total {
            if cancel.is_cancelled() {
                return Ok(());
            }
            let take = (total - written).min(SYNTHETIC_SAMPLE_RATE as usize / 10);
            let chunk: Vec<f32> = (0..take)
                .map(|offset| {
                    let t = (written + offset) as f32;
                    (t * step).sin() * 0.12
                })
                .collect();
            on_audio(&chunk);
            written += take;
            if !self.step.is_zero() {
                thread::sleep(self.step);
            }
        }
        Ok(())
    }
}

pub fn synthetic_engines(_config: &EngineConfig) -> EngineBundle {
    EngineBundle {
        engine: "synthetic".to_string(),
        recognizer: Box::new(SyntheticRecognizer),
        synthesizer: Box::new(SyntheticSynthesizer::new()),
    }
}

/// Synthetic output device that drains the bounded playback queue in real
/// time (10 ms ticks) so barge-in happens while audio is still playing.
pub struct SyntheticAudioIo {
    output: Option<OutputThread>,
}

struct OutputThread {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl SyntheticAudioIo {
    pub fn new() -> Self {
        Self { output: None }
    }
}

impl Default for SyntheticAudioIo {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SyntheticAudioIo {
    fn drop(&mut self) {
        self.stop_output();
    }
}

impl AudioIo for SyntheticAudioIo {
    fn list_devices(&self) -> Result<DeviceList, AudioError> {
        Ok(DeviceList {
            input: vec![AudioDeviceInfo {
                id: "synthetic-mic".to_string(),
                name: "Synthetic Microphone".to_string(),
                is_default: true,
            }],
            output: vec![AudioDeviceInfo {
                id: "synthetic-speaker".to_string(),
                name: "Synthetic Speaker".to_string(),
                is_default: true,
            }],
            default_input: Some("synthetic-mic".to_string()),
            default_output: Some("synthetic-speaker".to_string()),
        })
    }

    fn start_input(
        &mut self,
        _device: Option<&str>,
        _sink: SyncSender<InputBlock>,
    ) -> Result<(String, u32), AudioError> {
        Ok(("synthetic-mic".to_string(), 48_000))
    }

    fn start_output(
        &mut self,
        _device: Option<&str>,
        queue: Arc<PlaybackQueue>,
        notices: SyncSender<PlaybackNotice>,
    ) -> Result<(String, u32, Arc<Mutex<RenderTap>>), AudioError> {
        self.stop_output();
        let render = Arc::new(Mutex::new(RenderTap::new(48_000)));
        let thread_render = Arc::clone(&render);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let started = Instant::now();
        let handle = thread::spawn(move || {
            let frames = 480usize;
            let mut mono = vec![0.0_f32; frames];
            while !flag.load(Ordering::SeqCst) {
                let tick = Instant::now();
                let notice = queue.pop_mono(&mut mono);
                if let Some(mut notice) = notice {
                    notice.at_ms = started.elapsed().as_millis() as u64;
                    let _ = notices.try_send(notice);
                }
                if let Ok(mut tap) = thread_render.lock() {
                    tap.push_rendered(&mono);
                }
                let elapsed = tick.elapsed();
                if let Some(rest) = Duration::from_millis(10).checked_sub(elapsed) {
                    thread::sleep(rest);
                }
            }
        });
        self.output = Some(OutputThread {
            stop,
            handle: Some(handle),
        });
        Ok(("synthetic-speaker".to_string(), 48_000, render))
    }

    fn stop_input(&mut self) {}

    fn stop_output(&mut self) {
        if let Some(mut output) = self.output.take() {
            output.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = output.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Scripted timeline for the synthetic capture/STT side, configured from the
/// environment so the live daemon smoke test is deterministic.
#[derive(Debug, Clone)]
pub struct SyntheticScript {
    pub utterance: Option<String>,
    pub barge_after_ms: Option<u64>,
    pub barge_utterance: Option<String>,
    pub delay_ms: u64,
}

impl SyntheticScript {
    pub fn from_env() -> Self {
        let utterance = std::env::var("HUTCH_VOICE_SYNTHETIC_UTTERANCE")
            .ok()
            .or_else(|| Some("Hello Hutch".to_string()));
        let barge_after_ms = std::env::var("HUTCH_VOICE_SYNTHETIC_BARGE_AFTER_MS")
            .ok()
            .and_then(|value| value.parse().ok());
        let barge_utterance = std::env::var("HUTCH_VOICE_SYNTHETIC_BARGE_UTTERANCE").ok();
        let delay_ms = std::env::var("HUTCH_VOICE_SYNTHETIC_DELAY_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(10);
        Self {
            utterance,
            barge_after_ms,
            barge_utterance,
            delay_ms,
        }
    }

    pub fn partials_for(text: &str) -> Vec<String> {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.len() <= 1 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for count in 1..words.len() {
            out.push(words[..count].join(" "));
        }
        out
    }
}

/// Monotonic millisecond clock used for event timestamps.
pub fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_tts_streams_multiple_chunks_and_honors_cancel() {
        let mut synth = SyntheticSynthesizer::new();
        let chunks: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
        let sink_chunks = Arc::clone(&chunks);
        let sink: AudioSink = Arc::new(move |samples: &[f32]| {
            sink_chunks.lock().expect("lock").push(samples.len());
        });
        synth
            .synthesize("Hello there friend.", CancelToken::new(), sink.clone())
            .expect("synth");
        let first = chunks.lock().expect("lock").clone();
        assert!(
            first.len() > 1,
            "expected streaming chunks, got {:?}",
            first
        );

        let cancel = CancelToken::new();
        cancel.cancel();
        chunks.lock().expect("lock").clear();
        synth.synthesize("More text.", cancel, sink).expect("synth");
        assert!(chunks.lock().expect("lock").is_empty());
    }

    #[test]
    fn synthetic_script_builds_partial_prefixes() {
        let partials = SyntheticScript::partials_for("hello brave new world");
        assert_eq!(
            partials,
            vec![
                "hello".to_string(),
                "hello brave".to_string(),
                "hello brave new".to_string()
            ]
        );
        assert!(SyntheticScript::partials_for("hi").is_empty());
    }
}
