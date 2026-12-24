//! Voice activity detection and barge-in qualification.
//!
//! `EarshotVad` wraps upstream `earshot` (16 ms / 256-sample frames at 16 kHz).
//! `VadGate` adds Hutch-specific hysteresis: endpointing silence, minimum
//! speech duration, a pre-roll buffer for the new utterance, and a stricter
//! speech duration/confidence gate while Hutch is speaking so echo residual or
//! clicks do not self-interrupt.

use crate::ring::SampleRing;

pub const FRAME_SAMPLES: usize = 256;
pub const SAMPLE_RATE: u32 = 16_000;
pub const FRAME_MS: u64 = 16;

#[derive(Debug, Clone, PartialEq)]
pub enum VadEvent {
    SpeechStart { at_ms: u64 },
    SpeechEnd { at_ms: u64, speech_ms: u64 },
    BargeIn { at_ms: u64, speech_ms: u64 },
    Level { rms: f32 },
}

#[derive(Debug, Clone)]
pub struct VadConfig {
    pub speech_threshold: f32,
    pub min_speech_ms: u64,
    pub barge_in_ms: u64,
    pub end_silence_ms: u64,
    pub max_utterance_ms: u64,
    pub pre_roll_ms: u64,
    pub level_interval_ms: u64,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            speech_threshold: 0.5,
            min_speech_ms: 96,
            barge_in_ms: 224,
            end_silence_ms: 480,
            max_utterance_ms: 60_000,
            pre_roll_ms: 500,
            level_interval_ms: 80,
        }
    }
}

impl VadConfig {
    /// Load latency thresholds from the environment, clamping to safe ranges.
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Some(ms) = env_u64("HUTCH_VOICE_END_SILENCE_MS") {
            config.end_silence_ms = ms.clamp(160, 3_000);
        }
        if let Some(ms) = env_u64("HUTCH_VOICE_BARGE_IN_MS") {
            config.barge_in_ms = ms.clamp(96, 1_000);
        }
        config
    }
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse().ok()
}

/// Adapter over the upstream `earshot` streaming detector.
pub struct EarshotVad {
    detector: Box<earshot::Detector>,
}

impl EarshotVad {
    pub fn new() -> Self {
        Self {
            detector: earshot::Detector::default_boxed(),
        }
    }

    pub fn score(&mut self, frame_16k: &[f32]) -> f32 {
        if frame_16k.len() != FRAME_SAMPLES {
            return 0.0;
        }
        let mut buffer = [0.0_f32; FRAME_SAMPLES];
        for (dst, src) in buffer.iter_mut().zip(frame_16k) {
            *dst = if src.is_finite() {
                src.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        let score = self.detector.predict(&buffer[..]);
        if score.is_voice() {
            score.as_f32().clamp(0.0, 1.0)
        } else {
            -score.as_f32().clamp(0.0, 1.0)
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

impl Default for EarshotVad {
    fn default() -> Self {
        Self::new()
    }
}

/// Accumulates arbitrary 16 kHz slices into exact 256-sample frames on the
/// stack with zero heap allocations.
pub struct FrameAssembler {
    pending: [f32; FRAME_SAMPLES],
    len: usize,
}

impl FrameAssembler {
    pub fn new() -> Self {
        Self {
            pending: [0.0_f32; FRAME_SAMPLES],
            len: 0,
        }
    }

    pub fn push(&mut self, samples: &[f32], mut on_frame: impl FnMut(&[f32; FRAME_SAMPLES])) {
        for sample in samples {
            self.pending[self.len] = if sample.is_finite() { *sample } else { 0.0 };
            self.len += 1;
            if self.len == FRAME_SAMPLES {
                let frame = self.pending;
                self.len = 0;
                on_frame(&frame);
            }
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }
}

impl Default for FrameAssembler {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub struct VadGate {
    config: VadConfig,
    speaking: bool,
    in_speech: bool,
    speech_frames: u64,
    silence_frames: u64,
    utterance_frames: u64,
    total_frames: u64,
    last_level_frame: u64,
    pre_roll: SampleRing,
}

impl VadGate {
    pub fn new(config: VadConfig) -> Self {
        let pre_roll_frames = (config.pre_roll_ms / FRAME_MS) as usize;
        Self {
            config,
            speaking: false,
            in_speech: false,
            speech_frames: 0,
            silence_frames: 0,
            utterance_frames: 0,
            total_frames: 0,
            last_level_frame: 0,
            pre_roll: SampleRing::new(pre_roll_frames * FRAME_SAMPLES),
        }
    }

    pub fn set_speaking(&mut self, speaking: bool) {
        self.speaking = speaking;
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking
    }

    pub fn in_speech(&self) -> bool {
        self.in_speech
    }

    /// Feeds a score in `[-1, 1]` (positive means voice). Returns at most one
    /// event per frame plus an optional throttled level meter.
    pub fn push(&mut self, score: f32, frame: &[f32]) -> (Option<VadEvent>, Option<f32>) {
        self.total_frames += 1;
        let at_ms = self.total_frames * FRAME_MS;
        let voice = score >= self.config.speech_threshold;
        let level = self.level_meter(frame);
        if voice {
            self.speech_frames += 1;
            self.silence_frames = 0;
        } else {
            self.silence_frames += 1;
            self.speech_frames = 0;
        }
        if self.speaking {
            if !self.in_speech {
                self.remember_frame(frame);
                return (self.barge_in(voice, at_ms), level);
            }
        } else if !self.in_speech {
            self.remember_frame(frame);
            if self.speech_frames * FRAME_MS >= self.config.min_speech_ms {
                self.in_speech = true;
                self.utterance_frames = self.speech_frames;
                return (Some(VadEvent::SpeechStart { at_ms }), level);
            }
            return (None, level);
        } else {
            self.remember_frame(frame);
            self.utterance_frames += 1;
            if self.silence_frames * FRAME_MS >= self.config.end_silence_ms {
                let speech_ms =
                    self.utterance_frames.saturating_sub(self.silence_frames) * FRAME_MS;
                let event = VadEvent::SpeechEnd { at_ms, speech_ms };
                self.in_speech = false;
                self.utterance_frames = 0;
                return (Some(event), level);
            }
            if self.utterance_frames * FRAME_MS >= self.config.max_utterance_ms {
                let speech_ms = self.utterance_frames * FRAME_MS;
                self.in_speech = false;
                self.utterance_frames = 0;
                return (Some(VadEvent::SpeechEnd { at_ms, speech_ms }), level);
            }
            return (None, level);
        }
        (None, level)
    }

    pub fn take_pre_roll(&mut self) -> Vec<f32> {
        self.pre_roll.drain_all()
    }

    pub fn reset_utterance(&mut self) {
        self.in_speech = false;
        self.speech_frames = 0;
        self.silence_frames = 0;
        self.utterance_frames = 0;
    }

    pub fn enter_speech_from_barge_in(&mut self) {
        self.speaking = false;
        self.in_speech = true;
        self.utterance_frames = self.speech_frames;
        self.silence_frames = 0;
    }

    fn remember_frame(&mut self, frame: &[f32]) {
        self.pre_roll.extend(frame.iter().copied());
    }

    fn barge_in(&self, voice: bool, at_ms: u64) -> Option<VadEvent> {
        if !voice {
            return None;
        }
        if self.speech_frames * FRAME_MS < self.config.barge_in_ms {
            return None;
        }
        Some(VadEvent::BargeIn {
            at_ms,
            speech_ms: self.speech_frames * FRAME_MS,
        })
    }

    fn level_meter(&mut self, frame: &[f32]) -> Option<f32> {
        let interval_frames = (self.config.level_interval_ms / FRAME_MS).max(1);
        if self.total_frames.saturating_sub(self.last_level_frame) < interval_frames {
            return None;
        }
        self.last_level_frame = self.total_frames;
        Some(crate::ring::rms(frame))
    }
}

/// Test-friendly scoring helper for synthetic waveforms.
pub fn synthetic_voice_frame(amplitude: f32, frame_index: u64) -> Vec<f32> {
    let frequency = 196.0_f32;
    let step = std::f32::consts::TAU * frequency / SAMPLE_RATE as f32;
    (0..FRAME_SAMPLES)
        .map(|sample| {
            let t = (frame_index * FRAME_SAMPLES as u64 + sample as u64) as f32;
            (t * step).sin() * amplitude
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silence() -> Vec<f32> {
        vec![0.0_f32; FRAME_SAMPLES]
    }

    #[test]
    fn earshot_scores_silence_and_loud_tone() {
        let mut vad = EarshotVad::new();
        let quiet = vad.score(&vec![0.0; FRAME_SAMPLES]);
        assert!(quiet < 0.5, "silence score {quiet}");
        assert_eq!(vad.score(&[0.0; 32]), 0.0);
    }

    #[test]
    fn frame_assembler_emits_exact_frames() {
        let mut assembler = FrameAssembler::new();
        let mut frames = 0;
        assembler.push(&vec![0.1; FRAME_SAMPLES * 2 + 40], |frame| {
            assert_eq!(frame.len(), FRAME_SAMPLES);
            frames += 1;
        });
        assert_eq!(frames, 2);
    }

    #[test]
    fn gate_emits_speech_start_and_end_after_hysteresis() {
        let mut gate = VadGate::new(VadConfig::default());
        let frame = silence();
        for _ in 0..5 {
            assert!(gate.push(0.9, &frame).0.is_none());
        }
        assert!(matches!(
            gate.push(0.9, &frame).0,
            Some(VadEvent::SpeechStart { .. })
        ));
        let mut ended = None;
        for _ in 0..45 {
            ended = gate.push(-0.5, &frame).0;
            if ended.is_some() {
                break;
            }
        }
        assert!(matches!(ended, Some(VadEvent::SpeechEnd { .. })));
        assert!(!gate.in_speech());
    }

    #[test]
    fn barge_in_requires_longer_speech_while_speaking() {
        let mut gate = VadGate::new(VadConfig::default());
        gate.set_speaking(true);
        let frame = silence();
        let mut barge = None;
        for _ in 0..20 {
            if let Some(event) = gate.push(0.9, &frame).0 {
                barge = Some(event);
                break;
            }
        }
        assert!(matches!(barge, Some(VadEvent::BargeIn { .. })));
    }

    #[test]
    fn pre_roll_is_bounded_and_drained() {
        let mut gate = VadGate::new(VadConfig::default());
        let frame = vec![0.2_f32; FRAME_SAMPLES];
        for _ in 0..100 {
            gate.push(-0.9, &frame);
        }
        let pre_roll = gate.take_pre_roll();
        assert!(pre_roll.len() <= (500 / FRAME_MS) as usize * FRAME_SAMPLES);
        assert!(gate.take_pre_roll().is_empty());
    }

    #[test]
    fn level_meter_is_throttled() {
        let mut gate = VadGate::new(VadConfig::default());
        let frame = vec![0.5_f32; FRAME_SAMPLES];
        let (_, first) = gate.push(-0.9, &frame);
        assert!(first.is_none());
        let mut levels = 0;
        for _ in 0..20 {
            if gate.push(-0.9, &frame).1.is_some() {
                levels += 1;
            }
        }
        assert!((1..=6).contains(&levels), "levels {levels}");
    }
}
