//! Plain-language text for the voice bar: state summaries and error guidance.
//! Kept apart from `VoiceView` so the model file stays within the line limit.
//!
//! Keys named here are the ones terminals really deliver. Alt+letter arrives as
//! ESC-prefixed input everywhere; ctrl+shift and ctrl+alt chords do not (paste,
//! Alt+Enter, Alt+Tab), and key-release events need a protocol the TUI does not
//! enable, so push-to-talk is press to start and press again to send.

use super::voice::VoiceView;

pub const KEY_TOGGLE: &str = "alt+v";
pub const KEY_MUTE: &str = "alt+m";
pub const KEY_INTERRUPT: &str = "alt+i";
pub const KEY_TALK: &str = "ctrl+space";

/// One short, actionable sentence per daemon voice error code.
pub fn error_guidance(code: &str) -> Option<String> {
    let text = match code {
        "voice_model_missing" => {
            "Voice models are not installed. Install them in Desktop: Settings > Voice.".to_string()
        }
        "voice_engine_missing" => {
            "The hutch-voice host is missing. Rebuild or reinstall Hutch.".to_string()
        }
        "voice_device_unavailable" => {
            format!("No microphone or speaker found. Connect one, then press {KEY_TOGGLE}.")
        }
        "voice_device_disconnected" => {
            format!("Audio device disconnected. Reconnect it, then press {KEY_TOGGLE}.")
        }
        "provider_auth_missing" => {
            "No usable API key. Connect one in Providers (n), then try again.".to_string()
        }
        "voice_cloud_not_available" => {
            "Cloud voice is not available here. Local voice keeps speech on this computer."
                .to_string()
        }
        "voice_host_disconnected" | "voice_stream_closed" => {
            format!("The voice connection closed. Press {KEY_TOGGLE} to start again.")
        }
        "voice_start_timeout" => {
            format!(
                "Voice took too long to start. Check your audio devices, then press {KEY_TOGGLE}."
            )
        }
        "voice_session_active" => "Another voice session is active. End it first.".to_string(),
        "channel_unavailable" => "The Hutch daemon is not connected.".to_string(),
        _ => return None,
    };
    Some(text)
}

/// Daemon errors arrive as `code: message` (events) or `code (status) - message` (failed calls).
/// Text that is not in either shape has no code.
pub fn split_error(error: &str) -> (&str, &str) {
    let end = error
        .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
        .unwrap_or(error.len());
    let (code, tail) = error.split_at(end);
    if code.is_empty() {
        return ("", error);
    }
    if let Some(message) = tail.strip_prefix(": ") {
        return (code, message);
    }
    match tail
        .strip_prefix(" (")
        .and_then(|rest| rest.split_once(')'))
    {
        Some((_, message)) => (code, message.trim_start_matches(" - ")),
        None => ("", error),
    }
}

/// The daemon error code, kept visible on the bar's first line for support.
pub fn error_code(view: &VoiceView) -> Option<&str> {
    let (code, _) = split_error(view.error.as_deref()?);
    (!code.is_empty()).then_some(code)
}

fn error_summary(error: &str) -> String {
    let (code, message) = split_error(error);
    match error_guidance(code) {
        Some(guidance) => guidance,
        None if message.is_empty() => error.to_string(),
        None => message.to_string(),
    }
}

fn listening(view: &VoiceView) -> String {
    if !view.partial.trim().is_empty() {
        return format!("you: {}…", view.partial.trim());
    }
    if view.session_mode != "push_to_talk" {
        return "Listening — speak naturally".to_string();
    }
    if view.ptt_held {
        format!("Listening — press {KEY_TALK} to send")
    } else {
        format!("Quick dictation — press {KEY_TALK} to talk")
    }
}

fn working(view: &VoiceView, speaking: bool) -> String {
    let mic = if view.muted { " · mic muted" } else { "" };
    let said = view.final_text.trim();
    match (speaking, said.is_empty()) {
        (true, true) => format!("Speaking — {KEY_INTERRUPT} interrupt{mic}"),
        (true, false) => format!("you: {said} · speaking · {KEY_INTERRUPT} interrupt{mic}"),
        (false, true) => format!("Thinking…{mic}"),
        (false, false) => format!("you: {said}{mic}"),
    }
}

pub fn summary(view: &VoiceView) -> String {
    if let Some(error) = &view.error {
        return error_summary(error);
    }
    match view.display_state() {
        "starting" => "Starting voice mode…".to_string(),
        "muted" => format!("Microphone muted — {KEY_MUTE} unmute · {KEY_TOGGLE} end"),
        "listening" => listening(view),
        "thinking" => working(view, false),
        "speaking" => working(view, true),
        "interrupted" => "Interrupted — listening again".to_string(),
        _ => view
            .notice
            .clone()
            .unwrap_or_else(|| "Voice mode idle".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_both_daemon_error_formats() {
        assert_eq!(
            split_error("voice_model_missing: no installed asr model"),
            ("voice_model_missing", "no installed asr model")
        );
        assert_eq!(
            split_error("voice_model_missing (409) - no installed asr model"),
            ("voice_model_missing", "no installed asr model")
        );
        assert_eq!(split_error("plain failure"), ("", "plain failure"));
    }

    #[test]
    fn known_errors_get_short_guidance_that_fits_80_columns() {
        for code in [
            "voice_model_missing",
            "voice_engine_missing",
            "voice_device_unavailable",
            "voice_device_disconnected",
            "provider_auth_missing",
            "voice_cloud_not_available",
            "voice_host_disconnected",
            "voice_start_timeout",
            "voice_session_active",
            "channel_unavailable",
            "voice_stream_closed",
        ] {
            let text = error_guidance(code).expect(code);
            assert!(text.chars().count() <= 78, "{code}: {text}");
        }
        assert!(error_guidance("voice_made_up").is_none());
    }

    #[test]
    fn error_code_is_extracted_for_the_bar() {
        let mut view = VoiceView {
            error: Some("voice_device_unavailable (503) - no mic".to_string()),
            ..Default::default()
        };
        assert_eq!(error_code(&view), Some("voice_device_unavailable"));
        view.error = Some("plain failure".to_string());
        assert_eq!(error_code(&view), None);
    }

    #[test]
    fn unknown_errors_fall_back_to_the_daemon_message() {
        let view = VoiceView {
            error: Some("voice_made_up (500) - the daemon said this".to_string()),
            ..Default::default()
        };
        assert_eq!(summary(&view), "the daemon said this");
    }

    #[test]
    fn muting_while_hutch_speaks_keeps_the_speaking_state() {
        let mut view = VoiceView {
            active: true,
            state: "speaking".to_string(),
            muted: true,
            ..Default::default()
        };
        assert_eq!(view.display_state(), "speaking");
        assert!(summary(&view).contains("mic muted"));
        view.state = "listening".to_string();
        assert_eq!(view.display_state(), "muted");
        assert!(summary(&view).contains(KEY_MUTE));
    }
}
