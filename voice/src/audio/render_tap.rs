//! Bounded render-reference tap for acoustic echo cancellation.
//!
//! The output callback calls `push_rendered`, which only copies raw mono
//! samples into a fixed-size ring (no FFT, no heap allocation). The capture
//! worker calls `take_into` off the real-time thread to resample to 16 kHz.

use crate::resampler::StreamingResampler;
use crate::ring::SampleRing;

pub struct RenderTap {
    output_rate: u32,
    resampler: Option<StreamingResampler>,
    raw_ring: SampleRing,
    resampled_ring: SampleRing,
    scratch_raw: Vec<f32>,
    scratch_out: Vec<f32>,
}

impl RenderTap {
    pub fn new(output_rate: u32) -> Self {
        let resampler = if output_rate == 16_000 {
            None
        } else {
            StreamingResampler::new(output_rate, 16_000).ok()
        };
        let raw_cap = (output_rate as usize / 2).max(16_000);
        Self {
            output_rate,
            resampler,
            raw_ring: SampleRing::new(raw_cap),
            resampled_ring: SampleRing::new(8_000),
            scratch_raw: Vec::new(),
            scratch_out: Vec::new(),
        }
    }

    pub fn output_rate(&self) -> u32 {
        self.output_rate
    }

    /// Copy raw mono playback samples at `output_rate`. Allocation-free and
    /// safe to call inside the real-time audio callback.
    pub fn push_rendered(&mut self, samples: &[f32]) {
        self.raw_ring.extend(samples.iter().copied());
    }

    /// Drain rendered samples, resample to 16 kHz off the real-time callback,
    /// and fill `out` with exactly `max_samples` samples (zero-padded).
    pub fn take_into(&mut self, out: &mut Vec<f32>, max_samples: usize) {
        out.clear();
        out.reserve(max_samples);
        self.drain_raw_to_resampled();
        while out.len() < max_samples {
            out.push(self.resampled_ring.pop().unwrap_or(0.0));
        }
    }

    pub fn take(&mut self, max_samples: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(max_samples);
        self.take_into(&mut out, max_samples);
        out
    }

    pub fn clear(&mut self) {
        self.raw_ring.clear();
        self.resampled_ring.clear();
        self.scratch_raw.clear();
        self.scratch_out.clear();
        if let Some(resampler) = self.resampler.as_mut() {
            resampler.reset();
        }
    }

    fn drain_raw_to_resampled(&mut self) {
        if self.raw_ring.is_empty() {
            return;
        }
        if let Some(resampler) = self.resampler.as_mut() {
            self.scratch_raw.clear();
            while let Some(sample) = self.raw_ring.pop() {
                self.scratch_raw.push(sample);
            }
            self.scratch_out.clear();
            if resampler
                .process_into(&self.scratch_raw, &mut self.scratch_out)
                .is_ok()
            {
                self.resampled_ring.extend(self.scratch_out.iter().copied());
            }
        } else {
            while let Some(sample) = self.raw_ring.pop() {
                self.resampled_ring.push(sample);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_tap_resamples_and_pads_to_requested_frames() {
        let mut tap = RenderTap::new(48_000);
        tap.push_rendered(&vec![0.25_f32; 4_800]);
        let reference = tap.take(256);
        assert_eq!(reference.len(), 256);
        let mut empty = RenderTap::new(16_000);
        let silence = empty.take(32);
        assert_eq!(silence, vec![0.0; 32]);
    }
}
