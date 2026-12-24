//! Audio worker: resampling, echo cancellation, VAD, barge-in qualification
//! and streaming STT. Runs off the host loop on bounded channels.

mod state;

use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::aec::EchoCanceller;
use crate::audio::{InputBlock, PlaybackQueue, RenderTap};
use crate::engine::SpeechRecognizer;
use crate::host::recovery::SharedRenderSlot;
use crate::host::shared::{HostInput, SharedState, lock, send_event};
use crate::protocol::SessionMode;
use crate::resampler::StreamingResampler;
use crate::vad::{EarshotVad, VadConfig, VadEvent, VadGate};

pub(crate) use state::WorkerState;

pub struct AudioWorker {
    pub recognizer: Box<dyn SpeechRecognizer>,
    pub vad: EarshotVad,
    pub gate: VadGate,
    pub aec: Box<dyn EchoCanceller>,
    pub shared: Arc<SharedState>,
    pub render: SharedRenderSlot,
    pub queue: Arc<PlaybackQueue>,
    pub out: SyncSender<HostInput>,
    pub started: Instant,
}

impl AudioWorker {
    pub fn new(
        recognizer: Box<dyn SpeechRecognizer>,
        aec: Box<dyn EchoCanceller>,
        shared: Arc<SharedState>,
        render: SharedRenderSlot,
        queue: Arc<PlaybackQueue>,
        out: SyncSender<HostInput>,
        started: Instant,
    ) -> Self {
        Self {
            recognizer,
            vad: EarshotVad::new(),
            gate: VadGate::new(VadConfig::from_env()),
            aec,
            shared,
            render,
            queue,
            out,
            started,
        }
    }

    pub(crate) fn initial_state(&self) -> WorkerState {
        WorkerState::new(self.shared.epoch(), self.shared.mode())
    }

    pub fn run(mut self, input: Receiver<InputBlock>) {
        let mut state = self.initial_state();
        while let Ok(block) = input.recv() {
            if self.shared.stop.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            self.process_block(&mut state, block);
        }
    }

    pub(crate) fn process_block(&mut self, state: &mut WorkerState, block: InputBlock) {
        if !self.resample_into(state, &block) || state.pcm_buf.is_empty() {
            return;
        }
        let speaking = self
            .shared
            .speaking
            .load(std::sync::atomic::Ordering::SeqCst);
        self.aec.set_speaking(speaking);
        let render: Arc<Mutex<RenderTap>> = Arc::clone(&lock(&self.render));
        lock(&render).take_into(&mut state.reference_buf, state.pcm_buf.len());
        state.cleaned_buf.clear();
        state.cleaned_buf.reserve(state.pcm_buf.len());
        self.aec
            .process(&state.pcm_buf, &state.reference_buf, &mut state.cleaned_buf);
        let mut cleaned = std::mem::take(&mut state.cleaned_buf);
        let mut assembler = std::mem::take(&mut state.assembler);
        assembler.push(&cleaned, |frame| self.process_frame(state, frame));
        state.assembler = assembler;
        cleaned.clear();
        state.cleaned_buf = cleaned;
    }

    fn resample_into(&mut self, state: &mut WorkerState, block: &InputBlock) -> bool {
        if block.sample_rate != state.sample_rate {
            state.sample_rate = block.sample_rate;
            state.resampler = if block.sample_rate == 16_000 {
                None
            } else {
                StreamingResampler::new(block.sample_rate, 16_000).ok()
            };
        }
        state.pcm_buf.clear();
        match state.resampler.as_mut() {
            Some(resampler) => resampler
                .process_into(&block.samples, &mut state.pcm_buf)
                .is_ok(),
            None => {
                state.pcm_buf.extend(
                    block
                        .samples
                        .iter()
                        .map(|s| if s.is_finite() { *s } else { 0.0 }),
                );
                true
            }
        }
    }

    fn refresh_state(&mut self, state: &mut WorkerState) {
        state::refresh_state(self, state);
    }

    fn process_frame(&mut self, state: &mut WorkerState, frame: &[f32]) {
        let score = self.vad.score(frame);
        self.process_scored_frame(state, score, frame);
    }

    pub(crate) fn process_scored_frame(
        &mut self,
        state: &mut WorkerState,
        score: f32,
        frame: &[f32],
    ) {
        self.refresh_state(state);
        let speaking = self
            .shared
            .speaking
            .load(std::sync::atomic::Ordering::SeqCst);
        self.gate.set_speaking(speaking);
        let (event, level) = self.gate.push(score, frame);
        if let Some(level) = level {
            send_event(
                &self.out,
                HostInput::Level {
                    epoch: state.epoch,
                    rms: level,
                },
            );
        }
        if state.muted {
            return;
        }
        match state.mode {
            SessionMode::HandsFree => self.hands_free(state, speaking, event, frame),
            SessionMode::PushToTalk => self.push_to_talk(state, speaking, event, frame),
        }
    }

    fn hands_free(
        &mut self,
        state: &mut WorkerState,
        speaking: bool,
        event: Option<VadEvent>,
        frame: &[f32],
    ) {
        if speaking && !state.in_utterance {
            let allow_barge = self
                .shared
                .barge_in
                .load(std::sync::atomic::Ordering::SeqCst)
                && !self.aec.is_half_duplex();
            if allow_barge && let Some(VadEvent::BargeIn { at_ms, speech_ms }) = event {
                self.fire_barge_in(state, at_ms, speech_ms, true);
                self.gate.enter_speech_from_barge_in();
                state.in_utterance = true;
                state.from_barge_in = true;
                let pre_roll = self.gate.take_pre_roll();
                if pre_roll.is_empty() {
                    self.accept_samples(state, frame);
                } else {
                    self.accept_samples(state, &pre_roll);
                }
            }
            return;
        }
        match event {
            Some(VadEvent::SpeechStart { at_ms }) if !state.in_utterance => {
                self.start_utterance(state, at_ms, frame);
            }
            Some(VadEvent::SpeechEnd { at_ms, speech_ms }) => {
                let _ = self.out.send(HostInput::VadEnd {
                    epoch: state.epoch,
                    at_ms,
                    speech_ms,
                });
                self.finish_utterance(state);
            }
            _ => {}
        }
        if state.in_utterance {
            if !matches!(event, Some(VadEvent::SpeechStart { .. })) {
                self.accept_samples(state, frame);
            }
            if self.recognizer.endpoint() {
                let at_ms = self.now_ms();
                let _ = self.out.send(HostInput::VadEnd {
                    epoch: state.epoch,
                    at_ms,
                    speech_ms: 0,
                });
                self.finish_utterance(state);
            }
        }
    }

    fn push_to_talk(
        &mut self,
        state: &mut WorkerState,
        speaking: bool,
        _event: Option<VadEvent>,
        frame: &[f32],
    ) {
        let held = self
            .shared
            .ptt_held
            .load(std::sync::atomic::Ordering::SeqCst);
        if held && speaking && !state.in_utterance {
            self.fire_barge_in(state, self.now_ms(), 0, false);
        }
        if held {
            if state.in_utterance {
                self.accept_samples(state, frame);
            } else {
                self.start_utterance(state, self.now_ms(), frame);
            }
            return;
        }
        if state.in_utterance {
            let _ = self.out.send(HostInput::VadEnd {
                epoch: state.epoch,
                at_ms: self.now_ms(),
                speech_ms: 0,
            });
            self.finish_utterance(state);
        }
    }

    fn start_utterance(&mut self, state: &mut WorkerState, at_ms: u64, frame: &[f32]) {
        self.recognizer.reset();
        state.in_utterance = true;
        state.last_partial.clear();
        let _ = self.out.send(HostInput::VadStart {
            epoch: state.epoch,
            at_ms,
        });
        let pre_roll = self.gate.take_pre_roll();
        if pre_roll.is_empty() {
            self.accept_samples(state, frame);
        } else {
            self.accept_samples(state, &pre_roll);
        }
    }

    fn accept_samples(&mut self, state: &mut WorkerState, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        match self.recognizer.accept(samples) {
            Ok(Some(partial)) => self.emit_text(state, partial.text, partial.stability),
            Ok(None) => {}
            Err(error) => {
                let _ = self.out.send(HostInput::EngineError {
                    epoch: state.epoch,
                    code: error.code,
                    message: error.message,
                });
            }
        }
    }

    fn emit_text(&mut self, state: &mut WorkerState, text: String, stability: f32) {
        if text.is_empty() || text == state.last_partial {
            return;
        }
        state.last_partial = text.clone();
        let _ = self.out.send(HostInput::Partial {
            epoch: state.epoch,
            text,
            stability,
        });
    }

    fn finish_utterance(&mut self, state: &mut WorkerState) {
        let was_barge = state.from_barge_in;
        state.in_utterance = false;
        state.from_barge_in = false;
        self.gate.reset_utterance();
        match self.recognizer.finalize() {
            Ok(Some(final_text)) => {
                state.empty_barge_ins = 0;
                send_event(
                    &self.out,
                    HostInput::Final {
                        epoch: state.epoch,
                        text: final_text.text,
                        confidence: final_text.confidence,
                    },
                );
            }
            Ok(None) => self.note_empty_barge_in(state, was_barge),
            Err(error) => send_event(
                &self.out,
                HostInput::EngineError {
                    epoch: state.epoch,
                    code: error.code,
                    message: error.message,
                },
            ),
        }
        state.last_partial.clear();
    }

    fn note_empty_barge_in(&mut self, state: &mut WorkerState, was_barge: bool) {
        state::note_empty_barge_in(&mut self.aec, state, was_barge);
    }

    pub(crate) fn fire_barge_in(
        &mut self,
        state: &mut WorkerState,
        at_ms: u64,
        speech_ms: u64,
        continue_speech: bool,
    ) {
        let new_epoch = self.shared.bump_epoch();
        self.shared
            .speaking
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.queue.clear();
        state.epoch = new_epoch;
        self.recognizer.reset();
        if !continue_speech {
            self.gate.reset_utterance();
        }
        state.in_utterance = false;
        state.last_partial.clear();
        send_event(
            &self.out,
            HostInput::BargeIn {
                epoch: new_epoch,
                at_ms,
                speech_ms,
            },
        );
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
}

#[cfg(test)]
mod tests;
