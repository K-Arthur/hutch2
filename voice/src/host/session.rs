//! Session warm-up, audio/worker startup, and synthetic script timing.

use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::aec::build_canceller;
use crate::audio::{
    AudioIo, AudioStreamError, CpalAudioIo, InputBlock, PlaybackNotice, PlaybackQueue,
};
use crate::engine::{EngineBundle, EngineConfig, EngineError, SpeechSynthesizer, load_engines};
use crate::host::queue::{DEFAULT_TTS_QUEUE_CAPACITY, TtsJobQueue};
use crate::host::tts::TtsWorker;
use crate::host::worker::AudioWorker;
use crate::host::{HostInput, Pipeline, SyntheticAction};
use crate::models;
use crate::protocol::{HostKind, SessionMode};
use crate::synthetic::{SyntheticAudioIo, SyntheticScript};

pub(super) struct StartParams {
    pub mode: SessionMode,
    pub voice: Option<String>,
    pub asr_model: Option<String>,
    pub tts_model: Option<String>,
    pub device_in: Option<String>,
    pub device_out: Option<String>,
    pub synthetic: bool,
    pub barge_in: bool,
}

struct AudioStartup {
    input_rx: Receiver<InputBlock>,
    queue: Arc<PlaybackQueue>,
    render: Arc<Mutex<crate::audio::RenderTap>>,
}

type OpenedAudio = (String, String, u32, Arc<Mutex<crate::audio::RenderTap>>);

fn open_audio_streams(
    audio: &mut dyn AudioIo,
    params: &StartParams,
    queue: &Arc<PlaybackQueue>,
    notice_tx: std::sync::mpsc::SyncSender<PlaybackNotice>,
    input_tx: std::sync::mpsc::SyncSender<InputBlock>,
) -> Result<OpenedAudio, EngineError> {
    let (device_out, out_rate, render) = audio
        .start_output(params.device_out.as_deref(), Arc::clone(queue), notice_tx)
        .map_err(|error| EngineError::new(error.code, error.message))?;
    let (device_in, _input_rate) = audio
        .start_input(params.device_in.as_deref(), input_tx)
        .map_err(|error| {
            audio.stop_output();
            EngineError::new(error.code, error.message)
        })?;
    Ok((device_in, device_out, out_rate, render))
}

impl Pipeline {
    pub(super) fn start_session(
        &mut self,
        session_id: Option<String>,
        epoch: u64,
        params: StartParams,
    ) {
        if self.session_id.is_some() {
            self.emit_session_error("voice_session_active", "a voice session is already active");
            return;
        }
        let epoch = epoch.max(1);
        self.shared.set_epoch(epoch);
        self.shared.set_mode(params.mode);
        for flag in [
            &self.shared.speaking,
            &self.shared.muted,
            &self.shared.ptt_held,
            &self.shared.stop,
        ] {
            flag.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        self.shared
            .barge_in
            .store(params.barge_in, std::sync::atomic::Ordering::SeqCst);
        self.mode = params.mode;
        self.barge_in = params.barge_in;
        let env_synthetic = std::env::var("HUTCH_VOICE_SYNTHETIC").is_ok_and(|value| value == "1");
        self.synthetic = self.synthetic || params.synthetic || env_synthetic;
        self.session_id = session_id.clone();
        self.emitter.set_session(session_id);
        models::cleanup_tmp(&self.app_data);
        let bundle = match self.load_bundle(&params) {
            Ok(bundle) => bundle,
            Err(error) => {
                self.emit_session_error(&error.code, &error.message);
                return;
            }
        };
        if let Err(error) = self.start_workers(bundle, &params) {
            self.emit_session_error(&error.code, &error.message);
            self.teardown();
            return;
        }
        self.emitter.emit(
            epoch,
            HostKind::SessionStarted {
                device_in: self.device_in.clone(),
                device_out: self.device_out.clone(),
                sample_rate: self.output_rate(),
                mode: params.mode,
            },
        );
        self.start_synthetic_script();
    }

    fn load_bundle(&self, params: &StartParams) -> Result<EngineBundle, EngineError> {
        if self.synthetic {
            return load_engines(&EngineConfig {
                synthetic: true,
                asr_dir: None,
                tts_dir: None,
                asr_model: "synthetic".to_string(),
                tts_model: "synthetic".to_string(),
                voice: params.voice.clone(),
            });
        }
        let asr = models::resolve_installed(&self.app_data, "asr", params.asr_model.as_deref())
            .ok_or_else(|| {
                EngineError::new(
                    "voice_model_missing",
                    "the streaming ASR model is not installed; install it explicitly first",
                )
            })?;
        let tts = models::resolve_installed(&self.app_data, "tts", params.tts_model.as_deref())
            .ok_or_else(|| {
                EngineError::new(
                    "voice_model_missing",
                    "the Kokoro TTS model is not installed; install it explicitly first",
                )
            })?;
        load_engines(&EngineConfig {
            synthetic: false,
            asr_dir: Some(asr.1),
            tts_dir: Some(tts.1),
            asr_model: asr.0.id,
            tts_model: tts.0.id,
            voice: params.voice.clone(),
        })
    }

    fn start_workers(
        &mut self,
        bundle: EngineBundle,
        params: &StartParams,
    ) -> Result<(), EngineError> {
        let AudioStartup {
            input_rx,
            queue,
            render,
        } = self.start_audio(params)?;
        let out_rate = self.output_rate;
        self.start_tts(bundle.synthesizer, Arc::clone(&queue), out_rate);
        let render_slot = Arc::new(Mutex::new(render));
        self.render_slot = Some(Arc::clone(&render_slot));
        // Barge-in needs echo cancellation; with it off the mic is gated while Hutch speaks.
        let aec_enabled =
            self.barge_in && std::env::var("HUTCH_VOICE_AEC").map_or(true, |value| value != "off");
        let worker = AudioWorker::new(
            bundle.recognizer,
            build_canceller(aec_enabled),
            Arc::clone(&self.shared),
            render_slot,
            queue,
            self.out_tx.clone(),
            self.started,
        );
        self.audio_thread = Some(thread::spawn(move || worker.run(input_rx)));
        Ok(())
    }

    fn start_audio(&mut self, params: &StartParams) -> Result<AudioStartup, EngineError> {
        let mut audio: Box<dyn AudioIo> = if self.synthetic {
            Box::new(SyntheticAudioIo::new())
        } else {
            Box::new(CpalAudioIo::new())
        };
        let (input_tx, input_rx) = sync_channel::<InputBlock>(32);
        let (notice_tx, notice_rx) = sync_channel::<PlaybackNotice>(64);
        self.spawn_error_forwarder(&mut *audio);
        let notice_thread = self.spawn_notice_forwarder(notice_rx);
        let queue = Arc::new(PlaybackQueue::new(48_000 * 30));
        let (device_in, device_out, out_rate, render) =
            match open_audio_streams(&mut *audio, params, &queue, notice_tx, input_tx.clone()) {
                Ok(value) => value,
                Err(error) => {
                    audio.set_error_sink(None);
                    let _ = notice_thread.join();
                    return Err(error);
                }
            };
        self.store_audio_handles(audio, queue, &render, input_tx, notice_thread, out_rate);
        self.device_in = Some(device_in);
        self.device_out = Some(device_out);
        self.requested_device_in = params.device_in.clone();
        self.requested_device_out = params.device_out.clone();
        Ok(AudioStartup {
            input_rx,
            queue: self.queue.as_ref().map(Arc::clone).expect("queue"),
            render,
        })
    }

    fn spawn_error_forwarder(&self, audio: &mut dyn AudioIo) {
        let (err_tx, err_rx) = sync_channel::<AudioStreamError>(8);
        audio.set_error_sink(Some(err_tx));
        let err_out = self.out_tx.clone();
        thread::spawn(move || {
            while let Ok(err) = err_rx.recv() {
                if err_out.send(HostInput::DeviceError(err)).is_err() {
                    break;
                }
            }
        });
    }

    fn spawn_notice_forwarder(
        &self,
        notice_rx: Receiver<PlaybackNotice>,
    ) -> thread::JoinHandle<()> {
        let notice_out = self.out_tx.clone();
        thread::spawn(move || {
            while let Ok(notice) = notice_rx.recv() {
                if notice_out.send(HostInput::Playback(notice)).is_err() {
                    break;
                }
            }
        })
    }

    fn store_audio_handles(
        &mut self,
        audio: Box<dyn AudioIo>,
        queue: Arc<PlaybackQueue>,
        render: &Arc<Mutex<crate::audio::RenderTap>>,
        input_tx: std::sync::mpsc::SyncSender<InputBlock>,
        notice_thread: thread::JoinHandle<()>,
        out_rate: u32,
    ) {
        self.audio = Some(audio);
        self.queue = Some(queue);
        self.render = Some(Arc::clone(render));
        self.input_tx = Some(input_tx.clone());
        self.input_forward_tx = Some(input_tx);
        self.notice_thread = Some(notice_thread);
        self.output_rate = out_rate;
    }

    fn start_tts(
        &mut self,
        synthesizer: Box<dyn SpeechSynthesizer>,
        queue: Arc<PlaybackQueue>,
        out_rate: u32,
    ) {
        let jobs = Arc::new(TtsJobQueue::new(DEFAULT_TTS_QUEUE_CAPACITY));
        let worker = TtsWorker {
            synthesizer,
            queue_jobs: Arc::clone(&jobs),
            queue,
            out_rate,
            emitter: self.emitter.clone(),
            shared: Arc::clone(&self.shared),
            out: self.out_tx.clone(),
            started: self.started,
        };
        self.tts_queue = Some(jobs);
        self.tts_thread = Some(thread::spawn(move || worker.run()));
    }

    fn output_rate(&self) -> u32 {
        self.output_rate
    }

    fn start_synthetic_script(&mut self) {
        if !self.synthetic {
            return;
        }
        let script = SyntheticScript::from_env();
        if let Some(text) = script.utterance.clone() {
            let delay = Duration::from_millis(script.delay_ms);
            self.script_queue
                .push_at(Instant::now() + delay, SyntheticAction::Utterance(text));
        }
        self.script = Some(script);
    }

    pub(super) fn schedule_synthetic_barge(&mut self, _epoch: u64) {
        if !self.synthetic || !self.barge_in || self.barge_scheduled {
            return;
        }
        let Some(script) = &self.script else {
            return;
        };
        let Some(after_ms) = script.barge_after_ms else {
            return;
        };
        self.barge_scheduled = true;
        let at = Instant::now() + Duration::from_millis(after_ms);
        self.script_queue.push_at(at, SyntheticAction::BargeIn);
    }

    pub(super) fn process_script_actions(&mut self) {
        for _ in 0..8 {
            let Some(action) = self.script_queue.pop_due(Instant::now()) else {
                return;
            };
            match action {
                SyntheticAction::Utterance(text) => {
                    if !self.shared.muted.load(std::sync::atomic::Ordering::SeqCst) {
                        let epoch = self.shared.epoch();
                        self.emit_synthetic_utterance(&text, epoch);
                    }
                }
                SyntheticAction::BargeIn => {
                    let active = self
                        .shared
                        .speaking
                        .load(std::sync::atomic::Ordering::SeqCst)
                        || self.utterance.is_some();
                    if active {
                        let at_ms = self.now_ms();
                        self.handle_barge_in(0, at_ms, 256, true);
                    }
                }
            }
        }
    }

    pub(super) fn emit_synthetic_utterance(&mut self, text: &str, epoch: u64) {
        let at_ms = self.now_ms();
        self.emitter.emit(epoch, HostKind::VadSpeechStart { at_ms });
        for partial in SyntheticScript::partials_for(text) {
            self.emitter.emit(
                epoch,
                HostKind::SttPartial {
                    text: partial,
                    stability: 0.6,
                },
            );
        }
        self.emitter.emit(
            epoch,
            HostKind::VadSpeechEnd {
                at_ms,
                speech_ms: 300,
            },
        );
        if !text.trim().is_empty() {
            self.emitter.emit(
                epoch,
                HostKind::SttFinal {
                    text: text.to_string(),
                    confidence: 1.0,
                },
            );
        }
    }

    pub(super) fn emit_session_error(&self, code: &str, message: &str) {
        self.emitter.emit(
            self.shared.epoch(),
            HostKind::Error {
                code: code.to_string(),
                message: message.to_string(),
                recoverable: false,
            },
        );
    }
}
