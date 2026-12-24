//! Voice host main loop: one single-threaded event loop owns session state,
//! chunking, epochs and teardown. Workers communicate over channels; there are
//! no idle polling loops.

mod queue;
mod recovery;
mod session;
mod shared;
mod tts;
mod utterance;
mod worker;

use std::io::{self, BufRead};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crate::audio::{AudioIo, InputBlock, PlaybackQueue, RenderTap};
use crate::chunker::SentenceChunker;
use crate::models;
use crate::protocol::{CommandKind, CommandMessage, HostKind, SessionMode};

use queue::TtsJobQueue;
use recovery::SharedRenderSlot;
use session::StartParams;
pub use shared::{Emitter, HostInput, ScriptQueue, SharedState, SyntheticAction, Utterance};

pub struct Pipeline {
    app_data: PathBuf,
    emitter: Emitter,
    out_tx: SyncSender<HostInput>,
    receiver: Receiver<HostInput>,
    shared: Arc<SharedState>,
    synthetic: bool,
    started: Instant,
    session_id: Option<String>,
    mode: SessionMode,
    output_rate: u32,
    device_in: Option<String>,
    device_out: Option<String>,
    requested_device_in: Option<String>,
    requested_device_out: Option<String>,
    audio: Option<Box<dyn AudioIo>>,
    queue: Option<Arc<PlaybackQueue>>,
    render: Option<Arc<Mutex<RenderTap>>>,
    render_slot: Option<SharedRenderSlot>,
    input_tx: Option<SyncSender<InputBlock>>,
    input_forward_tx: Option<SyncSender<InputBlock>>,
    tts_queue: Option<Arc<TtsJobQueue>>,
    audio_thread: Option<JoinHandle<()>>,
    tts_thread: Option<JoinHandle<()>>,
    notice_thread: Option<JoinHandle<()>>,
    utterance: Option<Utterance>,
    chunker: SentenceChunker,
    script: Option<crate::synthetic::SyntheticScript>,
    script_queue: ScriptQueue,
    barge_scheduled: bool,
    barge_in: bool,
}

impl Pipeline {
    pub fn new(
        app_data: PathBuf,
        emitter: Emitter,
        synthetic: bool,
        out_tx: SyncSender<HostInput>,
        receiver: Receiver<HostInput>,
    ) -> Self {
        Self {
            app_data,
            emitter,
            out_tx,
            receiver,
            shared: Arc::new(SharedState::new(0)),
            synthetic,
            started: Instant::now(),
            session_id: None,
            mode: SessionMode::HandsFree,
            output_rate: 0,
            device_in: None,
            device_out: None,
            requested_device_in: None,
            requested_device_out: None,
            audio: None,
            queue: None,
            render: None,
            render_slot: None,
            input_tx: None,
            input_forward_tx: None,
            tts_queue: None,
            audio_thread: None,
            tts_thread: None,
            notice_thread: None,
            utterance: None,
            chunker: SentenceChunker::new(),
            script: None,
            script_queue: ScriptQueue::new(),
            barge_scheduled: false,
            barge_in: true,
        }
    }

    pub fn run(mut self) {
        while let Some(incoming) = self.next_input() {
            if let Some(input) = incoming
                && !self.handle_input(input)
            {
                break;
            }
            self.process_script_actions();
        }
        self.teardown();
    }

    fn next_input(&self) -> Option<Option<HostInput>> {
        match self.script_queue.next_deadline() {
            Some(deadline) => {
                let now = Instant::now();
                if deadline <= now {
                    return Some(None);
                }
                match self.receiver.recv_timeout(deadline - now) {
                    Ok(input) => Some(Some(input)),
                    Err(RecvTimeoutError::Timeout) => Some(None),
                    Err(RecvTimeoutError::Disconnected) => None,
                }
            }
            None => match self.receiver.recv() {
                Ok(input) => Some(Some(input)),
                Err(_) => None,
            },
        }
    }

    fn handle_input(&mut self, input: HostInput) -> bool {
        match input {
            HostInput::Command(command) => return self.handle_command(command),
            HostInput::Playback(notice) => self.handle_playback_notice(notice),
            HostInput::BargeIn {
                epoch,
                at_ms,
                speech_ms,
            } => self.handle_barge_in(epoch, at_ms, speech_ms, false),
            HostInput::FirstFrame { epoch, .. } => self.schedule_synthetic_barge(epoch),
            HostInput::PlaybackDrained {
                epoch,
                utterance_id,
                at_ms,
            } => self.handle_playback_finished(epoch, utterance_id, at_ms),
            HostInput::Partial {
                epoch,
                text,
                stability,
            } => self.emit_stamped(epoch, HostKind::SttPartial { text, stability }),
            HostInput::Final {
                epoch,
                text,
                confidence,
            } => self.emit_stamped(epoch, HostKind::SttFinal { text, confidence }),
            HostInput::VadStart { epoch, at_ms } => {
                self.emit_stamped(epoch, HostKind::VadSpeechStart { at_ms })
            }
            HostInput::VadEnd {
                epoch,
                at_ms,
                speech_ms,
            } => self.emit_stamped(epoch, HostKind::VadSpeechEnd { at_ms, speech_ms }),
            HostInput::Level { epoch, rms } => self.emit_stamped(epoch, HostKind::Level { rms }),
            HostInput::EngineError {
                epoch,
                code,
                message,
            } => self.emit_stamped(
                epoch,
                HostKind::Error {
                    code,
                    message,
                    recoverable: true,
                },
            ),
            HostInput::DeviceError(error) => self.handle_device_error(error),
            HostInput::Audio(_) => {}
            HostInput::StdinClosed => return false,
        }
        true
    }

    fn emit_stamped(&self, epoch: u64, kind: HostKind) {
        if self.current(epoch) {
            self.emitter.emit(epoch, kind);
        }
    }

    fn current(&self, epoch: u64) -> bool {
        epoch == self.shared.epoch()
    }

    fn handle_command(&mut self, command: CommandMessage) -> bool {
        if let Some(session) = &command.session_id
            && self.session_id.is_some()
            && self.session_id.as_deref() != Some(session.as_str())
        {
            return true;
        }
        let epoch = command.epoch;
        match command.kind {
            CommandKind::StartSession {
                mode,
                voice,
                asr_model,
                tts_model,
                device_in,
                device_out,
                synthetic,
                barge_in,
            } => self.start_session(
                command.session_id,
                epoch,
                StartParams {
                    mode,
                    voice,
                    asr_model,
                    tts_model,
                    device_in,
                    device_out,
                    synthetic,
                    barge_in,
                },
            ),
            CommandKind::SpeakStart { utterance_id } => self.begin_utterance(&utterance_id, epoch),
            CommandKind::SpeakText { text, is_final } => {
                self.push_speak_text(epoch, &text);
                if is_final {
                    self.close_utterance(epoch);
                }
            }
            CommandKind::SpeakEnd { utterance_id } => {
                if self.current(epoch)
                    && self
                        .utterance
                        .as_ref()
                        .is_some_and(|utterance| utterance.utterance_id == utterance_id)
                {
                    self.close_utterance(epoch);
                }
            }
            kind => return self.handle_control(epoch, kind),
        }
        true
    }

    fn handle_control(&mut self, epoch: u64, kind: CommandKind) -> bool {
        match kind {
            CommandKind::Interrupt => {
                let epoch = epoch.max(self.shared.epoch());
                self.interrupt(epoch, self.now_ms());
            }
            CommandKind::SetMuted { muted } => {
                self.shared.muted.store(muted, Ordering::SeqCst);
            }
            CommandKind::SetMode { mode } => {
                self.mode = mode;
                self.shared.set_mode(mode);
            }
            CommandKind::PushToTalk { held } => {
                self.shared.ptt_held.store(held, Ordering::SeqCst);
            }
            CommandKind::StopSession => {
                self.teardown();
                return false;
            }
            _ => {}
        }
        true
    }

    fn teardown(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.flush_audio();
        if let Some(utterance) = self.utterance.take() {
            utterance.cancel.cancel();
        }
        self.chunker.reset();
        self.input_tx.take();
        self.input_forward_tx.take();
        if let Some(queue) = self.tts_queue.take() {
            queue.close();
        }
        if let Some(mut audio) = self.audio.take() {
            audio.set_error_sink(None);
            audio.stop_input();
            audio.stop_output();
        }
        for slot in [
            &mut self.audio_thread,
            &mut self.notice_thread,
            &mut self.tts_thread,
        ] {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
        self.queue = None;
        self.render = None;
        self.render_slot = None;
        self.session_id = None;
        self.emitter.set_session(None);
        self.shared.speaking.store(false, Ordering::SeqCst);
        self.shared.stop.store(false, Ordering::SeqCst);
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        if self.session_id.is_some() || self.audio.is_some() || self.tts_thread.is_some() {
            self.teardown();
        }
    }
}

pub fn emit_ready(emitter: &Emitter, app_data: &std::path::Path, synthetic: bool) {
    let models: Vec<String> = models::status(app_data)
        .into_iter()
        .filter(|model| model.installed)
        .map(|model| model.id)
        .collect();
    emitter.emit(
        0,
        HostKind::Ready {
            engine_version: crate::ENGINE_VERSION.to_string(),
            engine: if synthetic {
                "synthetic".to_string()
            } else {
                "sherpa-onnx 2.0.4".to_string()
            },
            audio_backend: if synthetic {
                "synthetic".to_string()
            } else {
                "cpal".to_string()
            },
            synthetic,
            models,
        },
    );
}

pub fn run_stdio(app_data: PathBuf, synthetic: bool) -> io::Result<()> {
    let emitter = Emitter::new(Box::new(io::stdout()));
    let (tx, rx) = mpsc::sync_channel(256);
    let stdin_tx = tx.clone();
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else {
                break;
            };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match crate::protocol::decode_command(line) {
                Ok(command) => {
                    if stdin_tx.send(HostInput::Command(command)).is_err() {
                        return;
                    }
                }
                Err(error) => eprintln!("hutch-voice: invalid command: {error}"),
            }
        }
        let _ = stdin_tx.send(HostInput::StdinClosed);
    });
    emit_ready(&emitter, &app_data, synthetic);
    Pipeline::new(app_data, emitter, synthetic, tx, rx).run();
    Ok(())
}
