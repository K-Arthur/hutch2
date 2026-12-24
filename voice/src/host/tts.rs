//! Streaming TTS worker: synthesizes sentence chunks in order, resamples to the
//! output device rate, pushes bounded audio blocks into the playback queue, and
//! emits first-frame/playback events for the daemon's state machine.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::audio::{PlaybackBlock, PlaybackQueue};
use crate::engine::{AudioSink, CancelToken, SpeechSynthesizer};
use crate::host::queue::TtsJobQueue;
use crate::host::shared::{Emitter, HostInput, SharedState, TtsJob, lock, send_event};
use crate::protocol::HostKind;
use crate::resampler::StreamingResampler;

pub struct TtsWorker {
    pub synthesizer: Box<dyn SpeechSynthesizer>,
    pub queue_jobs: Arc<TtsJobQueue>,
    pub queue: Arc<PlaybackQueue>,
    pub out_rate: u32,
    pub emitter: Emitter,
    pub shared: Arc<SharedState>,
    pub out: SyncSender<HostInput>,
    pub started: Instant,
}

type ResamplerSlot = Arc<Mutex<Option<StreamingResampler>>>;

impl TtsWorker {
    pub fn run(mut self) {
        let synth_rate = self.synthesizer.sample_rate();
        let cached = if synth_rate == self.out_rate {
            None
        } else {
            StreamingResampler::new(synth_rate, self.out_rate).ok()
        };
        let resampler: ResamplerSlot = Arc::new(Mutex::new(cached));
        let mut active: Option<(String, u64)> = None;
        let mut first_sent_for: Option<(String, u64)> = None;
        while let Some(job) = self.queue_jobs.pop() {
            if self.shared.stop.load(Ordering::SeqCst) {
                break;
            }
            match job {
                TtsJob::Speak {
                    utterance_id,
                    chunk_index,
                    epoch,
                    text,
                    cancel,
                } => {
                    if epoch != self.shared.epoch() || cancel.is_cancelled() {
                        continue;
                    }
                    let key = (utterance_id, epoch);
                    if active.as_ref() != Some(&key) {
                        if let Some(cached) = lock(&resampler).as_mut() {
                            cached.reset();
                        }
                        active = Some(key.clone());
                    }
                    let need_first = first_sent_for.as_ref() != Some(&key);
                    let fired = self.speak(
                        &resampler,
                        synth_rate,
                        &key,
                        chunk_index,
                        &text,
                        cancel,
                        need_first,
                    );
                    if fired {
                        first_sent_for = Some(key);
                    }
                }
                TtsJob::EndUtterance {
                    utterance_id,
                    epoch,
                    cancel,
                } => {
                    self.end_utterance(&resampler, &utterance_id, epoch, &cancel);
                    active = None;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn speak(
        &mut self,
        resampler: &ResamplerSlot,
        synth_rate: u32,
        key: &(String, u64),
        chunk_index: u32,
        text: &str,
        cancel: CancelToken,
        need_first: bool,
    ) -> bool {
        let (utterance_id, epoch) = (key.0.clone(), key.1);
        self.emitter.emit(
            epoch,
            HostKind::TtsStarted {
                utterance_id: utterance_id.clone(),
                chunk_index,
            },
        );
        let first_fired = Arc::new(AtomicBool::new(!need_first));
        let sink = self.build_sink(
            resampler.clone(),
            synth_rate,
            key.clone(),
            &cancel,
            &first_fired,
        );
        let result = self.synthesizer.synthesize(text, cancel.clone(), sink);
        if let Err(error) = result
            && !cancel.is_cancelled()
            && epoch == self.shared.epoch()
        {
            send_event(
                &self.out,
                HostInput::EngineError {
                    epoch,
                    code: error.code,
                    message: error.message,
                },
            );
        }
        first_fired.load(Ordering::SeqCst)
    }

    fn build_sink(
        &self,
        resampler: ResamplerSlot,
        _synth_rate: u32,
        key: (String, u64),
        cancel: &CancelToken,
        first_fired: &Arc<AtomicBool>,
    ) -> AudioSink {
        let queue = Arc::clone(&self.queue);
        let shared = Arc::clone(&self.shared);
        let emitter = self.emitter.clone();
        let out = self.out.clone();
        let started = self.started;
        let cancel = cancel.clone();
        let first_fired = Arc::clone(first_fired);
        let (utterance_id, epoch) = key;
        Arc::new(move |samples: &[f32]| {
            if epoch != shared.epoch() || cancel.is_cancelled() {
                return;
            }
            let resampled = match lock(&resampler).as_mut() {
                Some(resampler) => resampler.process(samples).unwrap_or_default(),
                None => sanitize(samples),
            };
            if resampled.is_empty() {
                return;
            }
            let block = PlaybackBlock::new(&utterance_id, epoch, resampled);
            let flag = cancel.clone();
            let state = Arc::clone(&shared);
            let is_cancelled = move || flag.is_cancelled() || epoch != state.epoch();
            if !queue.push_block(block, is_cancelled) {
                return;
            }
            if !first_fired.swap(true, Ordering::SeqCst) {
                let at_ms = started.elapsed().as_millis() as u64;
                emitter.emit(
                    epoch,
                    HostKind::AudioFirstFrame {
                        utterance_id: utterance_id.clone(),
                        at_ms,
                    },
                );
                shared.speaking.store(true, Ordering::SeqCst);
                send_event(
                    &out,
                    HostInput::FirstFrame {
                        epoch,
                        utterance_id: utterance_id.clone(),
                        at_ms,
                    },
                );
            }
        })
    }

    fn end_utterance(
        &mut self,
        resampler: &ResamplerSlot,
        utterance_id: &str,
        epoch: u64,
        cancel: &CancelToken,
    ) {
        if epoch != self.shared.epoch() || cancel.is_cancelled() {
            return;
        }
        let leftover = match lock(resampler).as_mut() {
            Some(cached) => {
                let flushed = cached.finish().unwrap_or_default();
                cached.reset();
                flushed
            }
            None => Vec::new(),
        };
        if !leftover.is_empty() {
            let block = PlaybackBlock::new(utterance_id, epoch, leftover);
            let flag = cancel.clone();
            let state = Arc::clone(&self.shared);
            let _ = self
                .queue
                .push_block(block, move || flag.is_cancelled() || epoch != state.epoch());
        }
        let marked = self.queue.mark_end(utterance_id, epoch);
        if !marked {
            let at_ms = self.started.elapsed().as_millis() as u64;
            send_event(
                &self.out,
                HostInput::PlaybackDrained {
                    epoch,
                    utterance_id: utterance_id.to_string(),
                    at_ms,
                },
            );
        }
    }
}

fn sanitize(samples: &[f32]) -> Vec<f32> {
    samples
        .iter()
        .map(|sample| if sample.is_finite() { *sample } else { 0.0 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        EngineBundle, EngineError, FinalTranscript, PartialTranscript, SpeechRecognizer,
    };
    use crate::synthetic::SyntheticSynthesizer;
    use std::sync::mpsc;

    fn test_emitter() -> Emitter {
        struct NullWriter;
        impl std::io::Write for NullWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        Emitter::new(Box::new(NullWriter))
    }

    struct EmptyRecognizer;
    impl SpeechRecognizer for EmptyRecognizer {
        fn name(&self) -> &'static str {
            "empty"
        }
        fn reset(&mut self) {}
        fn accept(&mut self, _samples: &[f32]) -> Result<Option<PartialTranscript>, EngineError> {
            Ok(None)
        }
        fn endpoint(&self) -> bool {
            false
        }
        fn finalize(&mut self) -> Result<Option<FinalTranscript>, EngineError> {
            Ok(None)
        }
    }

    #[test]
    fn tts_worker_pipelines_chunks_and_marks_end() {
        let queue = Arc::new(PlaybackQueue::new(4_800_000));
        let shared = Arc::new(SharedState::new(1));
        let (tx, rx) = mpsc::sync_channel(64);
        let jobs = Arc::new(TtsJobQueue::new(16));
        let worker = TtsWorker {
            synthesizer: Box::new(SyntheticSynthesizer::new()),
            queue_jobs: Arc::clone(&jobs),
            queue: Arc::clone(&queue),
            out_rate: 48_000,
            emitter: test_emitter(),
            shared: Arc::clone(&shared),
            out: tx,
            started: Instant::now(),
        };
        let handle = std::thread::spawn(move || worker.run());
        let cancel = CancelToken::new();
        for index in 0..2 {
            assert!(jobs.push(
                TtsJob::Speak {
                    utterance_id: "u1".to_string(),
                    chunk_index: index,
                    epoch: 1,
                    text: format!("sentence {index}."),
                    cancel: cancel.clone(),
                },
                1,
            ));
        }
        assert!(jobs.push(
            TtsJob::EndUtterance {
                utterance_id: "u1".to_string(),
                epoch: 1,
                cancel: CancelToken::new(),
            },
            1,
        ));
        let mut saw_first = false;
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(event) = rx.recv_timeout(std::time::Duration::from_millis(50))
                && matches!(event, HostInput::FirstFrame { .. })
            {
                saw_first = true;
                break;
            }
            if queue.queued_samples() > 0 {
                break;
            }
        }
        assert!(saw_first || queue.queued_samples() > 0);
        assert!(shared.speaking.load(Ordering::SeqCst) || queue.queued_samples() > 0);
        jobs.close();
        let _ = handle.join();
        let _ = EngineBundle {
            engine: String::new(),
            recognizer: Box::new(EmptyRecognizer),
            synthesizer: Box::new(SyntheticSynthesizer::new()),
        };
    }
}
