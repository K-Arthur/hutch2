//! Active voice session state: canonical state machine, in-memory partials,
//! epoch/cancel bookkeeping and SSE event publishing.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::json::Json;

use super::events::EventLog;
use super::host::HostProcess;
use super::state::{VoiceState, VoiceStateMachine};

pub const CANCEL_TIMEOUT: Duration = Duration::from_secs(2);
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
pub const LEVEL_MIN_INTERVAL: Duration = Duration::from_millis(80);

pub struct PendingCancel {
    pub run_id: String,
    pub epoch: u64,
    pub deadline: Instant,
}

pub struct ActiveSession {
    pub id: String,
    pub mode: String,
    pub session_mode: String,
    pub private: bool,
    pub bot_id: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub asr_model: Option<String>,
    pub tts_model: Option<String>,
    pub voice: Option<String>,
    pub device_in: Option<String>,
    pub device_out: Option<String>,
    pub machine: VoiceStateMachine,
    pub events: Arc<EventLog>,
    pub host: Option<HostProcess>,
    pub started: bool,
    pub run_id: Option<String>,
    pub utterance_id: Option<String>,
    pub partial: Option<String>,
    pub muted: bool,
    pub speak_open: bool,
    pub text_sent: bool,
    pub tts_active: bool,
    pub run_ended: bool,
    pub cancel_pending: Option<PendingCancel>,
    pub pending_final: Option<String>,
    pub last_activity: Instant,
    pub created_at: String,
    pub last_level: Option<Instant>,
}

impl ActiveSession {
    pub fn new(
        id: String,
        session_mode: String,
        request: &super::StartVoiceRequest,
        events: Arc<EventLog>,
    ) -> Self {
        let mut machine = VoiceStateMachine::new();
        let _ = machine.start_session();
        Self {
            id,
            mode: "local".to_string(),
            session_mode,
            private: request.private,
            bot_id: request.bot_id.clone(),
            model: request.model.clone(),
            provider: request.provider.clone(),
            asr_model: request.asr_model.clone(),
            tts_model: request.tts_model.clone(),
            voice: request.voice.clone(),
            device_in: request.device_in.clone(),
            device_out: request.device_out.clone(),
            machine,
            events,
            host: None,
            started: false,
            run_id: None,
            utterance_id: None,
            partial: None,
            muted: false,
            speak_open: false,
            text_sent: false,
            tts_active: false,
            run_ended: false,
            cancel_pending: None,
            pending_final: None,
            last_activity: Instant::now(),
            created_at: crate::time::now_rfc3339(),
            last_level: None,
        }
    }

    pub fn epoch(&self) -> u64 {
        self.machine.epoch()
    }

    pub fn state(&self) -> VoiceState {
        self.machine.state()
    }

    pub fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    pub fn send(&self, line: String) -> Result<(), String> {
        match &self.host {
            Some(host) => host.send(&line),
            None => Err("voice host is not running".to_string()),
        }
    }

    pub fn snapshot(&self) -> Json {
        Json::object(vec![
            ("session_id", Json::string(&self.id)),
            ("state", Json::string(self.state().as_str())),
            ("detail", Json::string(self.machine.detail())),
            ("epoch", Json::from(self.epoch())),
            ("utterance_id", optional(&self.utterance_id)),
            ("run_id", optional(&self.run_id)),
            ("partial", optional(&self.partial)),
            ("error", self.error_json()),
            ("mode", Json::string(&self.mode)),
            ("session_mode", Json::string(&self.session_mode)),
            ("bot_id", Json::string(&self.bot_id)),
            ("private", Json::from(self.private)),
            ("muted", Json::from(self.muted)),
            ("device_in", optional(&self.device_in)),
            ("device_out", optional(&self.device_out)),
            ("created_at", Json::string(&self.created_at)),
        ])
    }

    pub fn error_json(&self) -> Json {
        match self.machine.error() {
            Some(error) => Json::object(vec![
                ("code", Json::string(&error.code)),
                ("message", Json::string(&error.message)),
            ]),
            None => Json::Null,
        }
    }

    fn envelope(&self, seq: u64, extra: Vec<(&str, Json)>) -> Json {
        let mut entries = vec![
            ("seq", Json::from(seq)),
            ("session_id", Json::string(&self.id)),
            ("epoch", Json::from(self.epoch())),
            ("state", Json::string(self.state().as_str())),
            ("detail", Json::string(self.machine.detail())),
            ("muted", Json::from(self.muted)),
            ("session_mode", Json::string(&self.session_mode)),
            ("partial", optional(&self.partial)),
            ("run_id", optional(&self.run_id)),
            ("error", self.error_json()),
            ("at", Json::string(crate::time::now_rfc3339())),
        ];
        entries.extend(extra);
        Json::object(entries)
    }

    pub fn publish_state(&self) -> u64 {
        self.events
            .publish("voice.state", |seq| self.envelope(seq, Vec::new()))
    }

    pub fn publish_partial(&mut self, text: &str) -> u64 {
        let partial = text.to_string();
        self.partial = Some(text.to_string());
        self.events.publish("voice.partial", |seq| {
            self.envelope(seq, vec![("partial", Json::string(partial.clone()))])
        })
    }

    pub fn publish_final(&mut self, text: &str) -> u64 {
        self.events.publish("voice.final", |seq| {
            self.envelope(seq, vec![("text", Json::string(text))])
        })
    }

    pub fn publish_error(&self, code: &str, message: &str) -> u64 {
        self.events.publish("voice.error", |seq| {
            self.envelope(
                seq,
                vec![(
                    "error",
                    Json::object(vec![
                        ("code", Json::string(code)),
                        ("message", Json::string(message)),
                    ]),
                )],
            )
        })
    }

    pub fn publish_level(&mut self, rms: f64) -> Option<u64> {
        if let Some(last) = self.last_level
            && last.elapsed() < LEVEL_MIN_INTERVAL
        {
            return None;
        }
        self.last_level = Some(Instant::now());
        let rounded = (rms * 10_000.0).round() / 10_000.0;
        Some(self.events.publish("voice.level", |seq| {
            self.envelope(seq, vec![("rms", Json::from(rounded))])
        }))
    }

    pub fn fail(&mut self, code: &str, message: &str) {
        self.machine.on_error(code, message);
        self.publish_error(code, message);
        self.publish_state();
    }

    pub fn reset_turn(&mut self) {
        self.speak_open = false;
        self.text_sent = false;
        self.run_ended = false;
        self.partial = None;
        self.utterance_id = None;
        self.pending_final = None;
        self.cancel_pending = None;
    }

    pub fn turn_request(&self, prompt: String) -> super::VoiceTurnRequest {
        super::VoiceTurnRequest {
            session_id: self.id.clone(),
            epoch: self.epoch(),
            prompt,
            bot_id: self.bot_id.clone(),
            private: self.private,
            model: self.model.clone(),
            provider: self.provider.clone(),
        }
    }
}

fn optional(value: &Option<String>) -> Json {
    match value {
        Some(text) => Json::string(text),
        None => Json::Null,
    }
}
