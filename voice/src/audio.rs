//! Cross-platform audio I/O through upstream `cpal`, plus the pure playback
//! queue used by both the real device callbacks and tests.
//!
//! Devices are opened only for a voice session and released when the stream
//! is dropped (`stop_session`, host exit, or daemon shutdown).

use std::collections::VecDeque;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Condvar, Mutex};

use serde::{Deserialize, Serialize};

mod render_tap;
pub use render_tap::RenderTap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioError {
    pub code: &'static str,
    pub message: String,
}

impl AudioError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AudioError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceList {
    pub input: Vec<AudioDeviceInfo>,
    pub output: Vec<AudioDeviceInfo>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
}

#[derive(Debug, Clone)]
pub struct InputBlock {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackNotice {
    pub utterance_id: String,
    pub epoch: u64,
    pub at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct PlaybackBlock {
    pub utterance_id: String,
    pub epoch: u64,
    pub samples: Vec<f32>,
    pub end_of_utterance: bool,
    pub cursor: usize,
}

impl PlaybackBlock {
    pub fn new(utterance_id: &str, epoch: u64, samples: Vec<f32>) -> Self {
        Self {
            utterance_id: utterance_id.to_string(),
            epoch,
            samples,
            end_of_utterance: false,
            cursor: 0,
        }
    }
}

/// Bounded, thread-safe playback queue. The output callback drains it; the TTS
/// worker pushes at most `max_samples` ahead and blocks (condvar) when full.
pub struct PlaybackQueue {
    state: Mutex<QueueState>,
    space: Condvar,
    max_samples: usize,
}

struct QueueState {
    blocks: VecDeque<PlaybackBlock>,
    queued_samples: usize,
    flush_generation: u64,
}

impl PlaybackQueue {
    pub fn new(max_samples: usize) -> Self {
        Self {
            state: Mutex::new(QueueState {
                blocks: VecDeque::new(),
                queued_samples: 0,
                flush_generation: 0,
            }),
            space: Condvar::new(),
            max_samples: max_samples.max(1),
        }
    }

    pub fn push_block(&self, mut block: PlaybackBlock, is_cancelled: impl Fn() -> bool) -> bool {
        if block.samples.is_empty() {
            return true;
        }
        let len = block.samples.len().min(self.max_samples);
        if block.samples.len() > len {
            block.samples.truncate(len);
        }
        let mut guard = lock(&self.state);
        while guard.queued_samples + len > self.max_samples {
            if is_cancelled() {
                return false;
            }
            guard = match self
                .space
                .wait_timeout(guard, std::time::Duration::from_millis(20))
            {
                Ok((guard, _)) => guard,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
        if is_cancelled() {
            return false;
        }
        guard.queued_samples += len;
        guard.blocks.push_back(block);
        true
    }

    /// Marks the last queued block for `utterance_id` as its end. Returns
    /// `false` when no block for the utterance is queued (already drained).
    pub fn mark_end(&self, utterance_id: &str, epoch: u64) -> bool {
        let mut guard = lock(&self.state);
        let Some(block) = guard
            .blocks
            .iter_mut()
            .rev()
            .find(|block| block.utterance_id == utterance_id && block.epoch == epoch)
        else {
            return false;
        };
        block.end_of_utterance = true;
        true
    }

    pub fn clear(&self) {
        let mut guard = lock(&self.state);
        guard.blocks.clear();
        guard.queued_samples = 0;
        guard.flush_generation = guard.flush_generation.wrapping_add(1);
        self.space.notify_all();
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.state).blocks.is_empty()
    }

    pub fn queued_samples(&self) -> usize {
        lock(&self.state).queued_samples
    }

    /// Fill `frames` mono samples (used by tests and the synthetic backend).
    pub fn pop_mono(&self, frames: &mut [f32]) -> Option<PlaybackNotice> {
        let mut guard = lock(&self.state);
        let mut notice = None;
        for slot in frames.iter_mut() {
            let done = {
                let Some(block) = guard.blocks.front_mut() else {
                    *slot = 0.0;
                    continue;
                };
                *slot = block.samples[block.cursor];
                block.cursor += 1;
                block.cursor >= block.samples.len()
            };
            guard.queued_samples = guard.queued_samples.saturating_sub(1);
            if done {
                let finished = guard.blocks.pop_front().expect("front exists");
                if finished.end_of_utterance {
                    notice = Some(PlaybackNotice {
                        utterance_id: finished.utterance_id,
                        epoch: finished.epoch,
                        at_ms: 0,
                    });
                }
            }
        }
        let freed = guard.queued_samples + frames.len() <= self.max_samples;
        if freed {
            self.space.notify_all();
        }
        notice
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStreamError {
    pub is_input: bool,
    pub error: AudioError,
}

/// Abstraction over audio backends so the pipeline is testable headlessly.
pub trait AudioIo {
    fn list_devices(&self) -> Result<DeviceList, AudioError>;
    fn set_error_sink(&mut self, _sink: Option<SyncSender<AudioStreamError>>) {}
    fn start_input(
        &mut self,
        device: Option<&str>,
        sink: SyncSender<InputBlock>,
    ) -> Result<(String, u32), AudioError>;
    fn start_output(
        &mut self,
        device: Option<&str>,
        queue: Arc<PlaybackQueue>,
        notices: SyncSender<PlaybackNotice>,
    ) -> Result<(String, u32, Arc<Mutex<RenderTap>>), AudioError>;
    fn stop_input(&mut self);
    fn stop_output(&mut self);
}

/// Shared helper to open a playback path and its render reference tap.
pub fn open_output(
    io: &mut dyn AudioIo,
    device: Option<&str>,
    queue: Arc<PlaybackQueue>,
    notices: SyncSender<PlaybackNotice>,
) -> Result<(String, u32, Arc<Mutex<RenderTap>>), AudioError> {
    io.start_output(device, queue, notices)
}

/// Real device backend backed by `cpal`.
mod backend;
pub use backend::CpalAudioIo;

pub fn list_devices() -> Result<DeviceList, AudioError> {
    backend::list_devices()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_queue_plays_blocks_in_order_and_notifies_end() {
        let queue = PlaybackQueue::new(1_000);
        assert!(queue.push_block(PlaybackBlock::new("u1", 1, vec![0.1, 0.2, 0.3]), || false));
        assert!(queue.mark_end("u1", 1));
        let mut out = vec![0.0_f32; 5];
        let notice = queue.pop_mono(&mut out);
        assert_eq!(&out[..3], &[0.1, 0.2, 0.3]);
        assert_eq!(&out[3..], &[0.0, 0.0]);
        assert_eq!(
            notice,
            Some(PlaybackNotice {
                utterance_id: "u1".to_string(),
                epoch: 1,
                at_ms: 0
            })
        );
        assert!(queue.is_empty());
    }

    #[test]
    fn playback_queue_clear_drops_audio_without_notice() {
        let queue = PlaybackQueue::new(1_000);
        assert!(queue.push_block(PlaybackBlock::new("u1", 1, vec![0.5; 100]), || false));
        assert!(queue.mark_end("u1", 1));
        queue.clear();
        let mut out = vec![1.0_f32; 10];
        assert!(queue.pop_mono(&mut out).is_none());
        assert!(out.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn playback_queue_is_bounded_and_respects_cancel() {
        let queue = PlaybackQueue::new(8);
        assert!(queue.push_block(PlaybackBlock::new("u1", 1, vec![0.1; 4]), || false));
        let blocked = queue.push_block(PlaybackBlock::new("u1", 1, vec![0.1; 8]), || true);
        assert!(!blocked);
        let mut out = vec![0.0; 4];
        queue.pop_mono(&mut out);
        assert!(queue.push_block(PlaybackBlock::new("u1", 1, vec![0.1; 8]), || false));
        assert_eq!(queue.queued_samples(), 8);
    }

    #[test]
    fn mark_end_returns_false_for_unknown_utterance() {
        let queue = PlaybackQueue::new(100);
        assert!(!queue.mark_end("missing", 1));
    }
}
