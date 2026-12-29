use std::sync::Arc;

use crate::json::Json;

use super::problem::Problem;
use super::{ChannelState, PrivateRequest};

pub(super) struct CreateRun {
    pub key: String,
    pub prompt: String,
    pub bot_id: String,
    pub private: Option<PrivateRequest>,
    pub persistent: Option<bool>,
    pub verification: Option<crate::persistent::VerificationPlan>,
}

pub(super) fn parse(request: &crate::channel::http::Request) -> Result<CreateRun, Problem> {
    let Some(key) = request.header("idempotency-key") else {
        return Err(Problem::new(
            "idempotency_key_required",
            "Idempotency-Key is required",
        ));
    };
    if key.len() < 8 {
        return Err(Problem::new(
            "idempotency_key_invalid",
            "Idempotency-Key must be at least 8 characters",
        ));
    }
    let body = request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))?;
    let Some(prompt) = body.get("prompt").and_then(Json::as_str).map(str::trim) else {
        return Err(Problem::new("prompt_required", "prompt is required"));
    };
    if prompt.is_empty() {
        return Err(Problem::new("prompt_empty", "prompt must not be empty"));
    }
    let bot_id = body
        .get("bot_id")
        .and_then(Json::as_str)
        .unwrap_or("default")
        .to_string();
    let private = match body.get("private") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(value)) => *value,
        Some(_) => {
            return Err(Problem::new(
                "invalid_private_flag",
                "private must be a boolean",
            ));
        }
    };
    let model = optional_text(&body, "model_override")?;
    let provider = optional_text(&body, "provider")?;
    let persistent = parse_persistent(&body, private)?;
    let verification = parse_verification(&body)?;
    Ok(CreateRun {
        key: key.to_string(),
        prompt: prompt.to_string(),
        bot_id,
        private: private.then_some(PrivateRequest { model, provider }),
        persistent,
        verification,
    })
}

fn parse_persistent(body: &Json, private: bool) -> Result<Option<bool>, Problem> {
    let persistent = match body.get("persistent") {
        None | Some(Json::Null) => None,
        Some(Json::Bool(value)) => Some(*value),
        Some(_) => {
            return Err(Problem::new(
                "invalid_persistent_flag",
                "persistent must be a boolean",
            ));
        }
    };
    if private && persistent == Some(true) {
        return Err(Problem::new(
            "private_persistent_not_supported",
            "private runs cannot use Persistent mode",
        ));
    }
    Ok(persistent)
}

fn parse_verification(body: &Json) -> Result<Option<crate::persistent::VerificationPlan>, Problem> {
    match body.get("verification") {
        None | Some(Json::Null) => Ok(None),
        Some(value) => crate::persistent::VerificationPlan::parse(value)
            .map(Some)
            .map_err(|message| Problem::new("invalid_verification", message)),
    }
}

pub(super) fn start(
    state: &Arc<ChannelState>,
    create: CreateRun,
) -> Result<String, (u16, Problem)> {
    super::start_run(
        state,
        super::StartRequest {
            prompt: &create.prompt,
            bot_id: &create.bot_id,
            origin_channel: None,
            origin_ref: None,
            channel_record: None,
            run_record: None,
            private: create.private,
            persistent: create.persistent,
            verification: create.verification,
            conversation: None,
        },
    )
    .map_err(|(status, code, message)| {
        (status, Problem::new(code, message).retryable(status == 502))
    })
}

fn optional_text(body: &Json, key: &str) -> Result<Option<String>, Problem> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(value)) => Ok(Some(value.trim().to_string()).filter(|v| !v.is_empty())),
        Some(_) => Err(Problem::new(
            "invalid_field",
            format!("{key} must be a string"),
        )),
    }
}
