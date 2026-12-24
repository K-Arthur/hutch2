//! Versioned newline-delimited JSON protocol between the daemon and the
//! private `hutch-voice` stdio host. Audio samples never cross this boundary.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SessionMode {
    #[default]
    HandsFree,
    PushToTalk,
}

impl SessionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HandsFree => "hands_free",
            Self::PushToTalk => "push_to_talk",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hands_free" => Some(Self::HandsFree),
            "push_to_talk" => Some(Self::PushToTalk),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostMessage {
    pub v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub epoch: u64,
    #[serde(flatten)]
    pub kind: HostKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostKind {
    Ready {
        engine_version: String,
        engine: String,
        audio_backend: String,
        synthetic: bool,
        models: Vec<String>,
    },
    SessionStarted {
        device_in: Option<String>,
        device_out: Option<String>,
        sample_rate: u32,
        mode: SessionMode,
    },
    VadSpeechStart {
        at_ms: u64,
    },
    VadSpeechEnd {
        at_ms: u64,
        speech_ms: u64,
    },
    SttPartial {
        text: String,
        stability: f32,
    },
    SttFinal {
        text: String,
        confidence: f32,
    },
    TtsStarted {
        utterance_id: String,
        chunk_index: u32,
    },
    AudioFirstFrame {
        utterance_id: String,
        at_ms: u64,
    },
    PlaybackFinished {
        utterance_id: String,
        at_ms: u64,
    },
    BargeIn {
        at_ms: u64,
        speech_ms: u64,
    },
    Cancelled {
        at_ms: u64,
    },
    Level {
        rms: f32,
    },
    Error {
        code: String,
        message: String,
        recoverable: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandMessage {
    pub v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub epoch: u64,
    #[serde(flatten)]
    pub kind: CommandKind,
}

fn default_barge_in() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CommandKind {
    StartSession {
        mode: SessionMode,
        voice: Option<String>,
        asr_model: Option<String>,
        tts_model: Option<String>,
        device_in: Option<String>,
        device_out: Option<String>,
        synthetic: bool,
        /// When false the microphone is gated while Hutch speaks (half-duplex):
        /// no AEC, no scripted barge. Manual interrupt still works.
        #[serde(default = "default_barge_in")]
        barge_in: bool,
    },
    SpeakStart {
        utterance_id: String,
    },
    SpeakText {
        text: String,
        #[serde(rename = "final")]
        is_final: bool,
    },
    SpeakEnd {
        utterance_id: String,
    },
    Interrupt,
    SetMuted {
        muted: bool,
    },
    SetMode {
        mode: SessionMode,
    },
    PushToTalk {
        held: bool,
    },
    StopSession,
}

impl CommandMessage {
    pub fn new(session_id: Option<&str>, epoch: u64, kind: CommandKind) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            session_id: session_id.map(str::to_string),
            epoch,
            kind,
        }
    }

    pub fn encode_line(&self) -> Result<String, serde_json::Error> {
        let mut line = serde_json::to_string(self)?;
        line.push('\n');
        Ok(line)
    }
}

impl HostMessage {
    pub fn new(session_id: Option<&str>, epoch: u64, kind: HostKind) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            session_id: session_id.map(str::to_string),
            epoch,
            kind,
        }
    }

    pub fn encode_line(&self) -> Result<String, serde_json::Error> {
        let mut line = serde_json::to_string(self)?;
        line.push('\n');
        Ok(line)
    }
}

pub fn decode_host(line: &str) -> Result<HostMessage, String> {
    serde_json::from_str::<HostMessage>(line).map_err(|error| error.to_string())
}

pub fn decode_command(line: &str) -> Result<CommandMessage, String> {
    serde_json::from_str::<CommandMessage>(line).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_round_trip_is_flat_jsonl() {
        let command = CommandMessage::new(
            Some("voice-1"),
            3,
            CommandKind::SpeakText {
                text: "Hello there.".to_string(),
                is_final: true,
            },
        );
        let line = command.encode_line().expect("encode");
        assert_eq!(line.matches('\n').count(), 1);
        let value: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(value["v"], 1);
        assert_eq!(value["session_id"], "voice-1");
        assert_eq!(value["epoch"], 3);
        assert_eq!(value["type"], "speak_text");
        assert_eq!(value["final"], true);
        assert_eq!(decode_command(&line).expect("decode"), command);
    }

    #[test]
    fn host_event_round_trip() {
        let event = HostMessage::new(
            Some("voice-1"),
            2,
            HostKind::SttFinal {
                text: "hello hutch".to_string(),
                confidence: 0.9,
            },
        );
        let line = event.encode_line().expect("encode");
        assert_eq!(decode_host(&line).expect("decode"), event);
        assert!(decode_host("{\"v\":1,\"type\":\"nope\"}").is_err());
    }

    #[test]
    fn session_mode_parses_known_values() {
        assert_eq!(
            SessionMode::parse("hands_free"),
            Some(SessionMode::HandsFree)
        );
        assert_eq!(
            SessionMode::parse("push_to_talk"),
            Some(SessionMode::PushToTalk)
        );
        assert_eq!(SessionMode::parse("other"), None);
    }
}
