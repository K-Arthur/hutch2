//! Echo-safe barge-in boundary.
//!
//! The host owns playback, so it feeds the exact rendered PCM into the echo
//! canceller as the far-end reference. `DecibriEchoCanceller` wraps upstream
//! `decibri-aec` (pure Rust, Apache-2.0) at 16 kHz. When AEC cannot be created
//! or the user selects half-duplex mode, `HalfDuplexGate` suppresses the mic
//! while Hutch is speaking so the speaker cannot self-trigger, and barge-in
//! falls back to the manual interrupt / push-to-talk controls.

use crate::ring::rms;

pub trait EchoCanceller: Send {
    fn name(&self) -> &'static str;
    /// Notify the echo canceller whether playback is currently active.
    fn set_speaking(&mut self, _speaking: bool) {}
    /// Process one near-end 16 kHz block using the supplied render reference.
    fn process(&mut self, near: &[f32], reference: &[f32], out: &mut Vec<f32>);
    fn reset(&mut self);
    fn is_half_duplex(&self) -> bool {
        false
    }
}

/// Pure-Rust upstream AEC adapter. Runs at 16 kHz; blocks may be any length
/// because the upstream engine re-blocks internally.
pub struct DecibriEchoCanceller {
    inner: decibri_aec::Aec,
    scratch: Vec<f32>,
}

impl DecibriEchoCanceller {
    pub fn new() -> Result<Self, String> {
        let inner = decibri_aec::Aec::new(decibri_aec::AecConfig::default())
            .map_err(|error| error.to_string())?;
        Ok(Self {
            inner,
            scratch: Vec::new(),
        })
    }

    pub fn latency_samples(&self) -> usize {
        self.inner.latency_samples()
    }
}

impl EchoCanceller for DecibriEchoCanceller {
    fn name(&self) -> &'static str {
        "decibri-aec"
    }

    fn process(&mut self, near: &[f32], reference: &[f32], out: &mut Vec<f32>) {
        if !reference.is_empty() {
            self.inner.feed_reference(reference);
        }
        self.scratch.clear();
        if self.inner.process(near, &mut self.scratch).is_ok() {
            out.extend(self.scratch.iter().copied());
        } else {
            out.extend_from_slice(near);
        }
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.scratch.clear();
    }
}

/// Half-duplex fallback: mutes mic-into-VAD/STT while render audio is active.
pub struct HalfDuplexGate {
    speaking: bool,
    render_threshold: f32,
}

impl HalfDuplexGate {
    pub fn new(render_threshold: f32) -> Self {
        Self {
            speaking: false,
            render_threshold,
        }
    }

    pub fn set_speaking(&mut self, speaking: bool) {
        self.speaking = speaking;
    }
}

impl EchoCanceller for HalfDuplexGate {
    fn name(&self) -> &'static str {
        "half-duplex"
    }

    fn set_speaking(&mut self, speaking: bool) {
        self.speaking = speaking;
    }

    fn process(&mut self, near: &[f32], reference: &[f32], out: &mut Vec<f32>) {
        let render_active = rms(reference) >= self.render_threshold;
        if self.speaking && render_active {
            out.extend(std::iter::repeat_n(0.0_f32, near.len()));
        } else {
            out.extend_from_slice(near);
        }
    }

    fn reset(&mut self) {
        self.speaking = false;
    }

    fn is_half_duplex(&self) -> bool {
        true
    }
}

/// Build the configured echo canceller, falling back to half-duplex when the
/// upstream engine cannot be initialised. The chosen mode is always surfaced
/// to the daemon via `ready`/`session_started` metadata.
pub fn build_canceller(aec_enabled: bool) -> Box<dyn EchoCanceller> {
    if aec_enabled && let Ok(canceller) = DecibriEchoCanceller::new() {
        return Box::new(canceller);
    }
    Box::new(HalfDuplexGate::new(0.02))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_duplex_suppresses_mic_while_speaking_and_render_active() {
        let mut gate = HalfDuplexGate::new(0.01);
        gate.set_speaking(true);
        let near = vec![0.8_f32; 256];
        let reference = vec![0.4_f32; 256];
        let mut out = Vec::new();
        gate.process(&near, &reference, &mut out);
        assert!(out.iter().all(|sample| *sample == 0.0));
        out.clear();
        gate.process(&near, &[0.0; 256], &mut out);
        assert_eq!(out, near);
    }

    #[test]
    fn half_duplex_passes_audio_when_not_speaking() {
        let mut gate = HalfDuplexGate::new(0.01);
        let near = vec![0.3_f32; 128];
        let mut out = Vec::new();
        gate.process(&near, &[0.9; 128], &mut out);
        assert_eq!(out, near);
        assert!(gate.is_half_duplex());
    }

    #[test]
    fn decibri_canceller_processes_blocks_and_resets() {
        let mut aec = DecibriEchoCanceller::new().expect("aec");
        assert!(aec.latency_samples() < 16_000);
        let reference = vec![0.2_f32; 512];
        let near = vec![0.05_f32; 512];
        let mut out = Vec::new();
        aec.process(&near, &reference, &mut out);
        assert!(!out.is_empty());
        assert!(out.iter().all(|sample| sample.is_finite()));
        aec.reset();
        out.clear();
        aec.process(&[0.0; 256], &[0.0; 256], &mut out);
        assert!(out.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn build_canceller_falls_back_when_disabled() {
        let canceller = build_canceller(false);
        assert_eq!(canceller.name(), "half-duplex");
        assert!(canceller.is_half_duplex());
    }
}
