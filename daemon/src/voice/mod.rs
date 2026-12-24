//! Hutch Voice: daemon-owned session state, `/v1/voice/*` control surface,
//! SSE events, lazy `hutch-voice` host supervision and model/device catalog.
//! No work happens at daemon startup unless a voice route is called.

pub mod devices;
pub mod events;
pub mod host;
pub mod models;
pub mod protocol;
pub mod service;
pub mod session;
pub mod state;

pub use service::VoiceService;

#[derive(Debug, Clone)]
pub struct StartVoiceRequest {
    pub mode: String,
    pub session_mode: Option<String>,
    pub bot_id: String,
    pub private: bool,
    pub voice: Option<String>,
    pub asr_model: Option<String>,
    pub tts_model: Option<String>,
    pub device_in: Option<String>,
    pub device_out: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// Let the user speak over Hutch. False gates the mic while Hutch talks.
    pub barge_in: bool,
}

impl Default for StartVoiceRequest {
    fn default() -> Self {
        Self {
            mode: "local".to_string(),
            session_mode: None,
            bot_id: "default".to_string(),
            private: false,
            voice: None,
            asr_model: None,
            tts_model: None,
            device_in: None,
            device_out: None,
            provider: None,
            model: None,
            barge_in: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VoiceTurnRequest {
    pub session_id: String,
    pub epoch: u64,
    pub prompt: String,
    pub bot_id: String,
    pub private: bool,
    pub model: Option<String>,
    pub provider: Option<String>,
}

pub trait VoiceRunHost: Send + Sync {
    fn start_voice_run(&self, request: VoiceTurnRequest) -> Result<String, (u16, String, String)>;
    fn cancel_voice_run(&self, run_id: &str) -> Result<(), String>;
    fn run_terminal(&self, run_id: &str) -> bool;
}

pub type RouteError = (u16, String, String);
