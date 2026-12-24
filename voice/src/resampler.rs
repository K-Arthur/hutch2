//! Streaming sample-rate conversion using upstream `rubato`.
//!
//! The voice pipeline moves between the device rate (typically 48 kHz), the
//! 16 kHz model/APM rate, and the TTS model rate (typically 24 kHz). Buffers
//! are bounded and allocation happens only in `Output` buffers sized per call.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

use crate::ring::RingBuffer;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResampleError {
    UnsupportedRate(u32),
    Processing(String),
}

impl std::fmt::Display for ResampleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedRate(rate) => write!(formatter, "unsupported sample rate {rate}"),
            Self::Processing(message) => write!(formatter, "resampling failed: {message}"),
        }
    }
}

impl std::error::Error for ResampleError {}

/// Fixed-ratio streaming resampler. Input is chunked internally; partial
/// frames are buffered in a bounded FIFO until the next full chunk arrives.
pub struct StreamingResampler {
    rate_in: u32,
    rate_out: u32,
    inner: Option<Fft<f32>>,
    pending: RingBuffer<f32>,
    scratch_in: Vec<f32>,
    scratch_out: Vec<f32>,
}

impl StreamingResampler {
    pub fn new(rate_in: u32, rate_out: u32) -> Result<Self, ResampleError> {
        validate_rate(rate_in)?;
        validate_rate(rate_out)?;
        let inner = if rate_in == rate_out {
            None
        } else {
            let chunk = if rate_in >= 48_000 { 480 } else { 160 };
            let resampler = Fft::<f32>::new(
                rate_in as usize,
                rate_out as usize,
                chunk,
                1,
                FixedSync::Input,
            )
            .map_err(|error| ResampleError::Processing(error.to_string()))?;
            Some(resampler)
        };
        let scratch_cap = inner.as_ref().map(|r| r.input_frames_max()).unwrap_or(0);
        let out_cap = inner.as_ref().map(|r| r.output_frames_max()).unwrap_or(0);
        Ok(Self {
            rate_in,
            rate_out,
            inner,
            pending: RingBuffer::new((rate_in as usize).max(1)),
            scratch_in: Vec::with_capacity(scratch_cap),
            scratch_out: Vec::with_capacity(out_cap),
        })
    }

    pub fn rate_in(&self) -> u32 {
        self.rate_in
    }

    pub fn rate_out(&self) -> u32 {
        self.rate_out
    }

    /// Clear buffered input and reset internal FFT state without re-planning.
    pub fn reset(&mut self) {
        self.pending.clear();
        self.scratch_in.clear();
        self.scratch_out.clear();
        if let Some(inner) = self.inner.as_mut() {
            inner.reset();
        }
    }

    pub fn process(&mut self, input: &[f32]) -> Result<Vec<f32>, ResampleError> {
        let mut output = Vec::new();
        self.process_into(input, &mut output)?;
        Ok(output)
    }

    /// Resample `input` and append output samples into `out`, reusing internal
    /// scratch buffers to avoid per-chunk heap allocations.
    pub fn process_into(&mut self, input: &[f32], out: &mut Vec<f32>) -> Result<(), ResampleError> {
        let Some(inner) = self.inner.as_mut() else {
            out.extend(
                input
                    .iter()
                    .map(|sample| if sample.is_finite() { *sample } else { 0.0 }),
            );
            return Ok(());
        };
        self.pending
            .extend(input.iter().copied().filter(|s| s.is_finite()));
        loop {
            let needed = inner.input_frames_next();
            if self.pending.len() < needed {
                break;
            }
            self.scratch_in.clear();
            for _ in 0..needed {
                if let Some(sample) = self.pending.pop() {
                    self.scratch_in.push(sample);
                }
            }
            let out_len = inner.output_frames_next().max(1);
            self.scratch_out.resize(out_len, 0.0);
            resample_chunk_into(inner, &self.scratch_in, &mut self.scratch_out[..out_len])?;
            out.extend_from_slice(&self.scratch_out[..out_len]);
        }
        Ok(())
    }

    /// Flush leftover samples by zero-padding one final chunk.
    pub fn finish(&mut self) -> Result<Vec<f32>, ResampleError> {
        let Some(inner) = self.inner.as_mut() else {
            return Ok(Vec::new());
        };
        let needed = inner.input_frames_next();
        if self.pending.is_empty() || self.pending.len() > needed {
            return Ok(Vec::new());
        }
        self.scratch_in.clear();
        while let Some(sample) = self.pending.pop() {
            self.scratch_in.push(sample);
        }
        self.scratch_in.resize(needed, 0.0);
        let out_len = inner.output_frames_next().max(1);
        let mut out = vec![0.0_f32; out_len];
        resample_chunk_into(inner, &self.scratch_in, &mut out)?;
        Ok(out)
    }
}

fn validate_rate(rate: u32) -> Result<(), ResampleError> {
    if (8_000..=192_000).contains(&rate) {
        Ok(())
    } else {
        Err(ResampleError::UnsupportedRate(rate))
    }
}

fn resample_chunk_into(
    inner: &mut Fft<f32>,
    frames: &[f32],
    out: &mut [f32],
) -> Result<(), ResampleError> {
    let input = InterleavedSlice::new(frames, 1, frames.len())
        .map_err(|error| ResampleError::Processing(error.to_string()))?;
    let mut output = InterleavedSlice::new_mut(out, 1, out.len())
        .map_err(|error| ResampleError::Processing(error.to_string()))?;
    inner
        .process_into_buffer(&input, &mut output, None)
        .map_err(|error| ResampleError::Processing(error.to_string()))?;
    Ok(())
}

fn sanitize(input: &[f32]) -> Vec<f32> {
    input
        .iter()
        .map(|sample| if sample.is_finite() { *sample } else { 0.0 })
        .collect()
}

/// Resample a complete clip (e.g. one synthesized TTS chunk) in one pass.
pub fn resample_all(input: &[f32], rate_in: u32, rate_out: u32) -> Result<Vec<f32>, ResampleError> {
    validate_rate(rate_in)?;
    validate_rate(rate_out)?;
    let clean = sanitize(input);
    if clean.is_empty() || rate_in == rate_out {
        return Ok(clean);
    }
    let mut resampler = Fft::<f32>::new(
        rate_in as usize,
        rate_out as usize,
        1024,
        1,
        FixedSync::Input,
    )
    .map_err(|error| ResampleError::Processing(error.to_string()))?;
    let frames = clean.len();
    let adapter = InterleavedSlice::new(&clean, 1, frames)
        .map_err(|error| ResampleError::Processing(error.to_string()))?;
    let output = resampler
        .process_all(&adapter, frames, None)
        .map_err(|error| ResampleError::Processing(error.to_string()))?;
    Ok(output.take_data())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_rate_is_passthrough_and_sanitized() {
        let mut resampler = StreamingResampler::new(16_000, 16_000).expect("resampler");
        let out = resampler.process(&[0.25, f32::NAN, -0.5]).expect("process");
        assert_eq!(out, vec![0.25, 0.0, -0.5]);
        assert!(resampler.finish().expect("finish").is_empty());
    }

    #[test]
    fn rejects_out_of_range_rates() {
        assert_eq!(
            StreamingResampler::new(100, 16_000).err(),
            Some(ResampleError::UnsupportedRate(100))
        );
    }

    #[test]
    fn downsamples_48k_to_16k_by_about_three() {
        let input: Vec<f32> = (0..4_800).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let out = resample_all(&input, 48_000, 16_000).expect("resample");
        let expected = input.len() / 3;
        assert!(
            (out.len() as i64 - expected as i64).abs() < 128,
            "len {}",
            out.len()
        );
        assert!(out.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn streaming_resampler_holds_partial_chunks() {
        let mut resampler = StreamingResampler::new(48_000, 16_000).expect("resampler");
        let small = vec![0.1_f32; 64];
        assert!(resampler.process(&small).expect("process").is_empty());
        let full = vec![0.1_f32; 2_000];
        let out = resampler.process(&full).expect("process");
        assert!(!out.is_empty());
    }
}
