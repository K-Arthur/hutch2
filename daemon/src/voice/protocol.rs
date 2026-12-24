//! Daemon side of the private stdio JSONL protocol with `hutch-voice`.
//! Written with the daemon's hand-written JSON so the daemon keeps no new
//! dependency; shapes mirror `voice/src/protocol.rs`.

use crate::json::{self, Json};

pub const PROTOCOL_VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq)]
pub enum HostEventKind {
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
        mode: String,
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
        stability: f64,
    },
    SttFinal {
        text: String,
        confidence: f64,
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
        rms: f64,
    },
    Error {
        code: String,
        message: String,
        recoverable: bool,
    },
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostEvent {
    pub session_id: Option<String>,
    pub epoch: u64,
    pub kind: HostEventKind,
}

pub fn parse_host_event(line: &str) -> Result<HostEvent, String> {
    let value = json::parse(line).map_err(|error| error.message)?;
    let version = value
        .get("v")
        .and_then(Json::as_u64)
        .unwrap_or(PROTOCOL_VERSION);
    if version != PROTOCOL_VERSION {
        return Err(format!("unsupported voice protocol version {version}"));
    }
    let session_id = value
        .get("session_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let epoch = value.get("epoch").and_then(Json::as_u64).unwrap_or(0);
    let kind_name = required_str(&value, "type")?;
    let kind = parse_kind(&value, &kind_name)?;
    Ok(HostEvent {
        session_id,
        epoch,
        kind,
    })
}

fn parse_kind(value: &Json, kind: &str) -> Result<HostEventKind, String> {
    if let Some(parsed) = parse_transcript_kind(value, kind)? {
        return Ok(parsed);
    }
    parse_playback_kind(value, kind)
}

fn parse_transcript_kind(value: &Json, kind: &str) -> Result<Option<HostEventKind>, String> {
    Ok(Some(match kind {
        "ready" => HostEventKind::Ready {
            engine_version: required_str(value, "engine_version")?,
            engine: optional_str(value, "engine").unwrap_or_default(),
            audio_backend: optional_str(value, "audio_backend").unwrap_or_default(),
            synthetic: value
                .get("synthetic")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            models: string_list(value, "models"),
        },
        "session_started" => HostEventKind::SessionStarted {
            device_in: optional_str(value, "device_in"),
            device_out: optional_str(value, "device_out"),
            sample_rate: value.get("sample_rate").and_then(Json::as_u64).unwrap_or(0) as u32,
            mode: optional_str(value, "mode").unwrap_or_else(|| "hands_free".to_string()),
        },
        "vad_speech_start" => HostEventKind::VadSpeechStart {
            at_ms: millis(value),
        },
        "vad_speech_end" => HostEventKind::VadSpeechEnd {
            at_ms: millis(value),
            speech_ms: value.get("speech_ms").and_then(Json::as_u64).unwrap_or(0),
        },
        "stt_partial" => HostEventKind::SttPartial {
            text: required_str(value, "text")?,
            stability: value.get("stability").and_then(Json::as_f64).unwrap_or(0.0),
        },
        "stt_final" => HostEventKind::SttFinal {
            text: required_str(value, "text")?,
            confidence: value
                .get("confidence")
                .and_then(Json::as_f64)
                .unwrap_or(0.0),
        },
        _ => return Ok(None),
    }))
}

fn parse_playback_kind(value: &Json, kind: &str) -> Result<HostEventKind, String> {
    Ok(match kind {
        "tts_started" => HostEventKind::TtsStarted {
            utterance_id: required_str(value, "utterance_id")?,
            chunk_index: value.get("chunk_index").and_then(Json::as_u64).unwrap_or(0) as u32,
        },
        "audio_first_frame" => HostEventKind::AudioFirstFrame {
            utterance_id: required_str(value, "utterance_id")?,
            at_ms: millis(value),
        },
        "playback_finished" => HostEventKind::PlaybackFinished {
            utterance_id: required_str(value, "utterance_id")?,
            at_ms: millis(value),
        },
        "barge_in" => HostEventKind::BargeIn {
            at_ms: millis(value),
            speech_ms: value.get("speech_ms").and_then(Json::as_u64).unwrap_or(0),
        },
        "cancelled" => HostEventKind::Cancelled {
            at_ms: millis(value),
        },
        "level" => HostEventKind::Level {
            rms: value.get("rms").and_then(Json::as_f64).unwrap_or(0.0),
        },
        "error" => HostEventKind::Error {
            code: required_str(value, "code")?,
            message: optional_str(value, "message").unwrap_or_default(),
            recoverable: value
                .get("recoverable")
                .and_then(Json::as_bool)
                .unwrap_or(false),
        },
        other => HostEventKind::Unknown(other.to_string()),
    })
}

fn millis(value: &Json) -> u64 {
    value.get("at_ms").and_then(Json::as_u64).unwrap_or(0)
}

fn required_str(value: &Json, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("voice event is missing {key}"))
}

fn optional_str(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

fn string_list(value: &Json, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub struct StartCommand {
    pub mode: String,
    pub voice: Option<String>,
    pub asr_model: Option<String>,
    pub tts_model: Option<String>,
    pub device_in: Option<String>,
    pub device_out: Option<String>,
    pub synthetic: bool,
    pub barge_in: bool,
}

pub fn start_session(session_id: &str, epoch: u64, command: &StartCommand) -> String {
    command_line(
        session_id,
        epoch,
        "start_session",
        vec![
            ("mode", Json::string(&command.mode)),
            ("voice", optional(&command.voice)),
            ("asr_model", optional(&command.asr_model)),
            ("tts_model", optional(&command.tts_model)),
            ("device_in", optional(&command.device_in)),
            ("device_out", optional(&command.device_out)),
            ("synthetic", Json::from(command.synthetic)),
            ("barge_in", Json::from(command.barge_in)),
        ],
    )
}

pub fn speak_start(session_id: &str, epoch: u64, utterance_id: &str) -> String {
    command_line(
        session_id,
        epoch,
        "speak_start",
        vec![("utterance_id", Json::string(utterance_id))],
    )
}

pub fn speak_text(session_id: &str, epoch: u64, text: &str, is_final: bool) -> String {
    command_line(
        session_id,
        epoch,
        "speak_text",
        vec![
            ("text", Json::string(text)),
            ("final", Json::from(is_final)),
        ],
    )
}

pub fn speak_end(session_id: &str, epoch: u64, utterance_id: &str) -> String {
    command_line(
        session_id,
        epoch,
        "speak_end",
        vec![("utterance_id", Json::string(utterance_id))],
    )
}

pub fn interrupt(session_id: &str, epoch: u64) -> String {
    command_line(session_id, epoch, "interrupt", Vec::new())
}

pub fn set_muted(session_id: &str, epoch: u64, muted: bool) -> String {
    command_line(
        session_id,
        epoch,
        "set_muted",
        vec![("muted", Json::from(muted))],
    )
}

pub fn set_mode(session_id: &str, epoch: u64, mode: &str) -> String {
    command_line(
        session_id,
        epoch,
        "set_mode",
        vec![("mode", Json::string(mode))],
    )
}

pub fn push_to_talk(session_id: &str, epoch: u64, held: bool) -> String {
    command_line(
        session_id,
        epoch,
        "push_to_talk",
        vec![("held", Json::from(held))],
    )
}

pub fn stop_session(session_id: &str, epoch: u64) -> String {
    command_line(session_id, epoch, "stop_session", Vec::new())
}

fn optional(value: &Option<String>) -> Json {
    match value {
        Some(text) => Json::string(text),
        None => Json::Null,
    }
}

fn command_line(session_id: &str, epoch: u64, kind: &str, mut fields: Vec<(&str, Json)>) -> String {
    let mut entries = vec![
        ("v", Json::from(PROTOCOL_VERSION)),
        ("session_id", Json::string(session_id)),
        ("epoch", Json::from(epoch)),
        ("type", Json::string(kind)),
    ];
    entries.append(&mut fields);
    let mut line = Json::object(entries).to_string();
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_host_events_including_optional_fields() {
        let event = parse_host_event(
            r#"{"v":1,"session_id":"s1","epoch":2,"type":"stt_final","text":"hello","confidence":0.9}"#,
        )
        .expect("parse");
        assert_eq!(event.session_id.as_deref(), Some("s1"));
        assert_eq!(event.epoch, 2);
        assert_eq!(
            event.kind,
            HostEventKind::SttFinal {
                text: "hello".to_string(),
                confidence: 0.9
            }
        );
        let error = parse_host_event(
            r#"{"v":1,"epoch":1,"type":"error","code":"voice_model_missing","message":"no"}"#,
        )
        .expect("parse error");
        assert!(
            matches!(error.kind, HostEventKind::Error { ref code, .. } if code == "voice_model_missing")
        );
        let unknown = parse_host_event(r#"{"v":1,"type":"future_event"}"#).expect("parse");
        assert_eq!(
            unknown.kind,
            HostEventKind::Unknown("future_event".to_string())
        );
        assert!(parse_host_event("not json").is_err());
        assert!(parse_host_event(r#"{"v":9,"type":"ready"}"#).is_err());
    }

    #[test]
    fn encodes_flat_command_lines_with_epoch_and_type() {
        let line = speak_text("s1", 3, "Hello there.", false);
        assert!(line.ends_with('\n'));
        let value = json::parse(line.trim()).expect("json");
        assert_eq!(value.get("v").and_then(Json::as_u64), Some(1));
        assert_eq!(value.get("session_id").and_then(Json::as_str), Some("s1"));
        assert_eq!(value.get("epoch").and_then(Json::as_u64), Some(3));
        assert_eq!(value.get("type").and_then(Json::as_str), Some("speak_text"));
        assert_eq!(value.get("final").and_then(Json::as_bool), Some(false));
        let start = start_session(
            "s1",
            1,
            &StartCommand {
                mode: "hands_free".to_string(),
                voice: None,
                asr_model: None,
                tts_model: None,
                device_in: None,
                device_out: None,
                synthetic: true,
                barge_in: false,
            },
        );
        let value = json::parse(start.trim()).expect("json");
        assert_eq!(
            value.get("type").and_then(Json::as_str),
            Some("start_session")
        );
        assert_eq!(value.get("synthetic").and_then(Json::as_bool), Some(true));
        assert_eq!(value.get("barge_in").and_then(Json::as_bool), Some(false));
        assert_eq!(value.get("voice"), Some(&Json::Null));
    }
}
