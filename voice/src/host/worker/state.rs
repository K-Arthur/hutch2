//! Worker state and empty barge-in echo-loop protection.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::aec::{EchoCanceller, HalfDuplexGate};
use crate::host::worker::AudioWorker;
use crate::protocol::SessionMode;
use crate::resampler::StreamingResampler;
use crate::vad::{FRAME_SAMPLES, FrameAssembler};

const EMPTY_BARGE_WINDOW: Duration = Duration::from_secs(10);
const EMPTY_BARGE_LIMIT: u8 = 2;

pub(crate) struct WorkerState {
    pub(crate) epoch: u64,
    pub(crate) in_utterance: bool,
    pub(crate) from_barge_in: bool,
    pub(crate) empty_barge_ins: u8,
    pub(crate) last_empty_barge_at: Option<Instant>,
    pub(crate) last_partial: String,
    pub(crate) muted: bool,
    pub(crate) mode: SessionMode,
    pub(crate) assembler: FrameAssembler,
    pub(crate) resampler: Option<StreamingResampler>,
    pub(crate) sample_rate: u32,
    pub(crate) pcm_buf: Vec<f32>,
    pub(crate) reference_buf: Vec<f32>,
    pub(crate) cleaned_buf: Vec<f32>,
}

impl WorkerState {
    pub(crate) fn new(epoch: u64, mode: SessionMode) -> Self {
        Self {
            epoch,
            in_utterance: false,
            from_barge_in: false,
            empty_barge_ins: 0,
            last_empty_barge_at: None,
            last_partial: String::new(),
            muted: false,
            mode,
            assembler: FrameAssembler::new(),
            resampler: None,
            sample_rate: 0,
            pcm_buf: Vec::with_capacity(FRAME_SAMPLES * 4),
            reference_buf: Vec::with_capacity(FRAME_SAMPLES * 4),
            cleaned_buf: Vec::with_capacity(FRAME_SAMPLES * 4),
        }
    }
}

pub(super) fn refresh_state(worker: &mut AudioWorker, state: &mut WorkerState) {
    let epoch = worker.shared.epoch();
    if epoch != state.epoch {
        state.epoch = epoch;
        worker.recognizer.reset();
        worker.gate.reset_utterance();
        state.in_utterance = false;
        state.from_barge_in = false;
        worker.gate.take_pre_roll();
        state.last_partial.clear();
        state.assembler.clear();
    }
    let muted = worker.shared.muted.load(Ordering::SeqCst);
    if muted != state.muted {
        state.muted = muted;
        worker.gate.reset_utterance();
        worker.gate.take_pre_roll();
        state.in_utterance = false;
        state.from_barge_in = false;
    }
    let mode = worker.shared.mode();
    if mode != state.mode {
        state.mode = mode;
        worker.gate.reset_utterance();
        state.in_utterance = false;
        state.from_barge_in = false;
    }
}

pub(super) fn note_empty_barge_in(
    aec: &mut Box<dyn EchoCanceller>,
    state: &mut WorkerState,
    was_barge: bool,
) {
    if !was_barge {
        return;
    }
    let now = Instant::now();
    let within = state
        .last_empty_barge_at
        .is_some_and(|last| now.duration_since(last) <= EMPTY_BARGE_WINDOW);
    state.empty_barge_ins = if within {
        state.empty_barge_ins.saturating_add(1)
    } else {
        1
    };
    state.last_empty_barge_at = Some(now);
    if state.empty_barge_ins >= EMPTY_BARGE_LIMIT && !aec.is_half_duplex() {
        *aec = Box::new(HalfDuplexGate::new(0.02));
        eprintln!("hutch-voice: switched to half-duplex after repeated empty barge-ins");
    }
}
