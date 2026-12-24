//! Shared state, event types and JSONL emitter for the voice host pipeline.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::audio::{AudioStreamError, InputBlock, PlaybackNotice};
use crate::engine::CancelToken;
use crate::protocol::{CommandMessage, HostKind, HostMessage, SessionMode};

pub struct SharedState {
    pub epoch: AtomicU64,
    pub speaking: AtomicBool,
    pub muted: AtomicBool,
    pub ptt_held: AtomicBool,
    pub barge_in: AtomicBool,
    pub stop: AtomicBool,
    pub mode: Mutex<SessionMode>,
}

impl SharedState {
    pub fn new(epoch: u64) -> Self {
        Self {
            epoch: AtomicU64::new(epoch),
            speaking: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            ptt_held: AtomicBool::new(false),
            barge_in: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            mode: Mutex::new(SessionMode::HandsFree),
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn set_epoch(&self, epoch: u64) {
        self.epoch.store(epoch, Ordering::SeqCst);
    }

    pub fn bump_epoch(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn mode(&self) -> SessionMode {
        lock(&self.mode).to_owned()
    }

    pub fn set_mode(&self, mode: SessionMode) {
        *lock(&self.mode) = mode;
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Thread-safe JSONL emitter shared by the main loop and workers.
#[derive(Clone)]
pub struct Emitter {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    session_id: Arc<Mutex<Option<String>>>,
}

impl Emitter {
    pub fn new(writer: Box<dyn Write + Send>) -> Self {
        Self {
            writer: Arc::new(Mutex::new(writer)),
            session_id: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_session(&self, session_id: Option<String>) {
        *lock(&self.session_id) = session_id;
    }

    pub fn session_id(&self) -> Option<String> {
        lock(&self.session_id).clone()
    }

    pub fn emit(&self, epoch: u64, kind: HostKind) {
        let session = self.session_id();
        let message = HostMessage::new(session.as_deref(), epoch, kind);
        let Ok(line) = message.encode_line() else {
            return;
        };
        if let Ok(mut writer) = self.writer.lock() {
            let _ = writer.write_all(line.as_bytes());
            let _ = writer.flush();
        }
    }
}

/// Events carried from workers and the stdin reader into the single host loop.
pub enum HostInput {
    Command(CommandMessage),
    Audio(InputBlock),
    Playback(PlaybackNotice),
    Partial {
        epoch: u64,
        text: String,
        stability: f32,
    },
    Final {
        epoch: u64,
        text: String,
        confidence: f32,
    },
    VadStart {
        epoch: u64,
        at_ms: u64,
    },
    VadEnd {
        epoch: u64,
        at_ms: u64,
        speech_ms: u64,
    },
    BargeIn {
        epoch: u64,
        at_ms: u64,
        speech_ms: u64,
    },
    Level {
        epoch: u64,
        rms: f32,
    },
    FirstFrame {
        epoch: u64,
        utterance_id: String,
        at_ms: u64,
    },
    PlaybackDrained {
        epoch: u64,
        utterance_id: String,
        at_ms: u64,
    },
    EngineError {
        epoch: u64,
        code: String,
        message: String,
    },
    DeviceError(AudioStreamError),
    StdinClosed,
}

/// Send an event on the bounded host channel. Lossy level meters drop when
/// full so workers never stall the audio pipeline.
pub fn send_event(tx: &SyncSender<HostInput>, event: HostInput) {
    if matches!(event, HostInput::Level { .. }) {
        let _ = tx.try_send(event);
    } else {
        let _ = tx.send(event);
    }
}

/// Turn state kept by the main loop for chunker/TTS job sequencing.
pub struct Utterance {
    pub utterance_id: String,
    pub epoch: u64,
    pub chunk_index: u32,
    pub cancel: CancelToken,
    pub closed: bool,
    pub first_frame_sent: bool,
    pub audio_written: bool,
}

/// TTS worker jobs.
pub enum TtsJob {
    Speak {
        utterance_id: String,
        chunk_index: u32,
        epoch: u64,
        text: String,
        cancel: CancelToken,
    },
    EndUtterance {
        utterance_id: String,
        epoch: u64,
        cancel: CancelToken,
    },
}

/// A small fixed-capacity queue used by the synthetic script timeline.
pub struct ScriptQueue {
    items: VecDeque<(Instant, SyntheticAction)>,
}

pub enum SyntheticAction {
    Utterance(String),
    BargeIn,
}

impl ScriptQueue {
    pub fn new() -> Self {
        Self {
            items: VecDeque::new(),
        }
    }

    pub fn push_at(&mut self, at: Instant, action: SyntheticAction) {
        if self.items.len() >= 16 {
            self.items.pop_front();
        }
        self.items.push_back((at, action));
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.items.front().map(|(at, _)| *at)
    }

    pub fn pop_due(&mut self, now: Instant) -> Option<SyntheticAction> {
        match self.items.front() {
            Some((at, _)) if *at <= now => self.items.pop_front().map(|(_, action)| action),
            _ => None,
        }
    }
}

impl Default for ScriptQueue {
    fn default() -> Self {
        Self::new()
    }
}
