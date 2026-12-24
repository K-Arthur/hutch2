//! Request validation, model preflight and startup timeout for voice sessions.

use std::time::Duration;

use crate::voice::{RouteError, StartVoiceRequest, models};

pub(super) fn validate_request(request: &StartVoiceRequest) -> Result<String, RouteError> {
    match request.mode.as_str() {
        "local" => {}
        "cloud" => {
            return Err((
                403,
                "voice_cloud_not_available".to_string(),
                "cloud realtime is not enabled in Phase 1; local voice only".to_string(),
            ));
        }
        other => {
            return Err((
                400,
                "voice_mode_invalid".to_string(),
                format!("unknown voice mode {other:?}"),
            ));
        }
    }
    let session_mode = request
        .session_mode
        .clone()
        .unwrap_or_else(|| "hands_free".to_string());
    if !matches!(session_mode.as_str(), "hands_free" | "push_to_talk") {
        return Err((
            400,
            "voice_session_mode_invalid".to_string(),
            "session_mode must be hands_free or push_to_talk".to_string(),
        ));
    }
    if request.bot_id.trim().is_empty() {
        return Err((
            400,
            "bot_id_invalid".to_string(),
            "bot_id must not be empty".to_string(),
        ));
    }
    Ok(session_mode)
}

pub(super) fn preflight_models(
    app_data: &std::path::Path,
    request: &StartVoiceRequest,
) -> Result<(), RouteError> {
    let entries = models::catalog();
    for (kind, requested) in [("asr", &request.asr_model), ("tts", &request.tts_model)] {
        match requested {
            Some(id) => {
                let Some(entry) = models::find_model(id) else {
                    return Err((
                        400,
                        "voice_model_unknown".to_string(),
                        format!("unknown {kind} model {id}"),
                    ));
                };
                if entry.kind != kind {
                    return Err((
                        400,
                        "voice_model_invalid".to_string(),
                        format!("model {id} is not a {kind} model"),
                    ));
                }
                if !models::is_installed(app_data, &entry) {
                    return Err((
                        409,
                        "voice_model_missing".to_string(),
                        format!("model {id} is not installed; install it explicitly first"),
                    ));
                }
            }
            None => {
                let installed = entries
                    .iter()
                    .any(|entry| entry.kind == kind && models::is_installed(app_data, entry));
                if !installed {
                    return Err((
                        409,
                        "voice_model_missing".to_string(),
                        format!("no installed {kind} voice model; install one explicitly first"),
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn start_timeout() -> Duration {
    std::env::var("HUTCH_VOICE_START_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_millis(30_000))
}
