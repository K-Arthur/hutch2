//! Bridge that runs voice turns through the normal channel run path.

use std::sync::Weak;

use crate::json::Json;
use crate::voice::{VoiceRunHost, VoiceTurnRequest};

use crate::channel::ChannelState;
use crate::channel::{PrivateRequest, RunRecordSpec, StartRequest, start_run};

pub(crate) struct ChannelVoiceRuns {
    pub state: Weak<ChannelState>,
}

impl VoiceRunHost for ChannelVoiceRuns {
    fn start_voice_run(&self, request: VoiceTurnRequest) -> Result<String, (u16, String, String)> {
        let Some(state) = self.state.upgrade() else {
            return Err((
                503,
                "voice_unavailable".to_string(),
                "the daemon is shutting down".to_string(),
            ));
        };
        let record = if request.private {
            None
        } else {
            Some(RunRecordSpec {
                source: "hutch:voice",
                reason: "voice session turn",
                raw: Json::object(vec![
                    ("session_id", Json::string(&request.session_id)),
                    ("epoch", Json::from(request.epoch)),
                ]),
            })
        };
        let private = request.private.then(|| PrivateRequest {
            model: request.model.clone(),
            provider: request.provider.clone(),
        });
        let start = StartRequest {
            prompt: &request.prompt,
            bot_id: &request.bot_id,
            origin_channel: Some("voice"),
            origin_ref: Some(request.session_id.clone()),
            channel_record: None,
            run_record: record,
            private,
            persistent: None,
            verification: None,
            conversation: None,
        };
        start_run(&state, start)
            .map_err(|(status, code, message)| (status, code.to_string(), message))
    }

    fn cancel_voice_run(&self, run_id: &str) -> Result<(), String> {
        let Some(state) = self.state.upgrade() else {
            return Err("the daemon is shutting down".to_string());
        };
        let supervisor = super::routes::supervisor(&state)?;
        supervisor
            .cancel_run(run_id)
            .map_err(|error| error.to_string())
    }

    fn run_terminal(&self, run_id: &str) -> bool {
        match self.state.upgrade() {
            Some(state) => state.run_terminal(run_id),
            None => true,
        }
    }
}

/// Extract a structured failure code and message from a terminal `run.ended`
/// record so missing-key or provider failures surface on the voice session.
pub(crate) fn extract_run_failure(record: &Json) -> Option<(String, String)> {
    let payload = record.get("payload")?;
    if payload.get("state").and_then(Json::as_str) != Some("failed") {
        return None;
    }
    if let Some(error) = payload.get("error") {
        let code = error
            .get("code")
            .and_then(Json::as_str)
            .unwrap_or("voice_run_failed");
        let message = error
            .get("message")
            .and_then(Json::as_str)
            .unwrap_or("the voice turn failed");
        return Some((code.to_string(), message.to_string()));
    }
    let text = payload
        .get("summary")
        .or_else(|| payload.get("content"))
        .and_then(Json::as_str)
        .unwrap_or("the voice turn failed");
    if let Some(rest) = text.strip_prefix("provider_auth_missing:") {
        return Some(("provider_auth_missing".to_string(), rest.trim().to_string()));
    }
    let code = if text.contains("provider_auth_missing") {
        "provider_auth_missing"
    } else {
        "voice_run_failed"
    };
    Some((code.to_string(), text.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn extracts_provider_auth_missing_from_failed_run_ended() {
        let record = json::parse(
            r#"{"type":"run.ended","run_id":"run-1","payload":{"state":"failed","summary":"provider_auth_missing: store an API key"}}"#,
        )
        .expect("json");
        assert_eq!(
            extract_run_failure(&record),
            Some((
                "provider_auth_missing".to_string(),
                "store an API key".to_string()
            ))
        );
        let ok =
            json::parse(r#"{"type":"run.ended","run_id":"r2","payload":{"state":"completed"}}"#)
                .expect("json");
        assert!(extract_run_failure(&ok).is_none());
    }
}
