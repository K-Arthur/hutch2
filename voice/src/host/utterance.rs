//! Turn control: sentence chunking into TTS jobs, interruption, barge-in and
//! playback completion handling.

use crate::audio::PlaybackNotice;
use crate::engine::CancelToken;
use crate::host::Pipeline;
use crate::host::shared::{TtsJob, Utterance, lock};
use crate::protocol::HostKind;

impl Pipeline {
    pub(super) fn begin_utterance(&mut self, utterance_id: &str, epoch: u64) {
        if !self.current(epoch) {
            return;
        }
        if let Some(old) = self.utterance.take() {
            old.cancel.cancel();
        }
        self.chunker.reset();
        self.utterance = Some(Utterance {
            utterance_id: utterance_id.to_string(),
            epoch,
            chunk_index: 0,
            cancel: CancelToken::new(),
            closed: false,
            first_frame_sent: false,
            audio_written: false,
        });
    }

    pub(super) fn push_speak_text(&mut self, epoch: u64, text: &str) {
        if !self.current(epoch)
            || self
                .utterance
                .as_ref()
                .is_none_or(|utterance| utterance.epoch != epoch)
        {
            return;
        }
        let chunks = self.chunker.push(text);
        for chunk in chunks {
            self.enqueue_chunk(chunk);
        }
    }

    pub(super) fn close_utterance(&mut self, epoch: u64) {
        if !self.current(epoch) {
            return;
        }
        let Some(utterance) = self.utterance.as_mut() else {
            return;
        };
        if utterance.epoch != epoch || utterance.closed {
            return;
        }
        utterance.closed = true;
        let utterance_id = utterance.utterance_id.clone();
        let epoch = utterance.epoch;
        let cancel = utterance.cancel.clone();
        let tail = self.chunker.finish();
        for chunk in tail {
            self.enqueue_chunk(chunk);
        }
        if let Some(queue) = &self.tts_queue {
            queue.push(
                TtsJob::EndUtterance {
                    utterance_id,
                    epoch,
                    cancel,
                },
                epoch,
            );
        }
    }

    fn enqueue_chunk(&mut self, text: String) {
        let Some(utterance) = self.utterance.as_mut() else {
            return;
        };
        let index = utterance.chunk_index;
        utterance.chunk_index += 1;
        if let Some(queue) = &self.tts_queue {
            queue.push(
                TtsJob::Speak {
                    utterance_id: utterance.utterance_id.clone(),
                    chunk_index: index,
                    epoch: utterance.epoch,
                    text,
                    cancel: utterance.cancel.clone(),
                },
                utterance.epoch,
            );
        }
    }

    pub(super) fn interrupt(&mut self, epoch: u64, at_ms: u64) {
        let was_active = self.utterance.is_some()
            || self
                .shared
                .speaking
                .swap(false, std::sync::atomic::Ordering::SeqCst);
        self.shared.set_epoch(epoch);
        self.flush_audio();
        if let Some(queue) = &self.tts_queue {
            queue.clear();
        }
        if let Some(utterance) = self.utterance.take() {
            utterance.cancel.cancel();
        }
        self.chunker.reset();
        if was_active {
            self.emitter.emit(epoch, HostKind::Cancelled { at_ms });
        }
    }

    pub(super) fn handle_barge_in(&mut self, epoch: u64, at_ms: u64, speech_ms: u64, bump: bool) {
        let epoch = if bump {
            self.shared.bump_epoch()
        } else {
            if epoch > self.shared.epoch() {
                self.shared.set_epoch(epoch);
            }
            self.shared.epoch()
        };
        let was_active = self.utterance.is_some()
            || self
                .shared
                .speaking
                .swap(false, std::sync::atomic::Ordering::SeqCst);
        self.flush_audio();
        if let Some(queue) = &self.tts_queue {
            queue.clear();
        }
        if let Some(utterance) = self.utterance.take() {
            utterance.cancel.cancel();
        }
        self.chunker.reset();
        self.emitter
            .emit(epoch, HostKind::BargeIn { at_ms, speech_ms });
        if was_active {
            self.emitter.emit(epoch, HostKind::Cancelled { at_ms });
        }
        if self.synthetic
            && let Some(text) = self
                .script
                .as_ref()
                .and_then(|script| script.barge_utterance.clone())
        {
            self.emit_synthetic_utterance(&text, epoch);
        }
    }

    pub(super) fn flush_audio(&mut self) {
        if let Some(queue) = &self.queue {
            queue.clear();
        }
        if let Some(render) = &self.render {
            lock(render).clear();
        }
    }

    pub(super) fn handle_playback_notice(&mut self, notice: PlaybackNotice) {
        let at_ms = self.now_ms();
        self.handle_playback_finished(notice.epoch, notice.utterance_id, at_ms);
    }

    pub(super) fn handle_playback_finished(
        &mut self,
        epoch: u64,
        utterance_id: String,
        at_ms: u64,
    ) {
        if !self.current(epoch) {
            return;
        }
        if self
            .utterance
            .as_ref()
            .is_some_and(|utterance| utterance.utterance_id == utterance_id)
        {
            self.utterance = None;
        }
        self.shared
            .speaking
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.emitter.emit(
            epoch,
            HostKind::PlaybackFinished {
                utterance_id,
                at_ms,
            },
        );
    }
}
