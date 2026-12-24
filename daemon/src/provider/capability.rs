use crate::json::Json;

use super::parse_json::{check_keys, optional_str, required_bool, required_str};
use super::types::{ModelMetadata, ProviderKind};

pub const EXECUTION_MODE_STANDARD: &str = "standard";
pub const EXECUTION_MODE_PERSISTENT: &str = "persistent";
pub const RESPONSES_PROTOCOL: &str = "responses";
pub const STATE_CHAINING_PREVIOUS_RESPONSE_ID: &str = "previous_response_id";
pub const STATE_CHAINING_CONTINUATION_LOOP: &str = "continuation_loop";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponsesApi {
    pub protocol: String,
    pub supported: bool,
    pub state_chaining: Option<String>,
    pub continuation_loop: bool,
    pub store_allowed: bool,
    pub streaming: bool,
    pub tools: bool,
    pub verified_at: Option<String>,
}

impl ResponsesApi {
    pub fn supports_persistent(&self) -> bool {
        let chained = self.state_chaining.as_deref() == Some(STATE_CHAINING_PREVIOUS_RESPONSE_ID)
            && self.store_allowed;
        let looped = self.continuation_loop
            || self.state_chaining.as_deref() == Some(STATE_CHAINING_CONTINUATION_LOOP);
        self.protocol == RESPONSES_PROTOCOL
            && self.supported
            && self.streaming
            && self.tools
            && (chained || looped)
            && self
                .verified_at
                .as_deref()
                .is_some_and(|value| !value.is_empty())
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("protocol", Json::string(&self.protocol)),
            ("supported", Json::from(self.supported)),
            ("state_chaining", Json::from(self.state_chaining.clone())),
            ("continuation_loop", Json::from(self.continuation_loop)),
            ("store_allowed", Json::from(self.store_allowed)),
            ("streaming", Json::from(self.streaming)),
            ("tools", Json::from(self.tools)),
            ("verified_at", Json::from(self.verified_at.clone())),
        ])
    }
}

impl ModelMetadata {
    pub fn supports_persistent(&self) -> bool {
        self.persistent_reason().is_ok()
    }

    pub fn persistent_reason(&self) -> Result<(), String> {
        if !self
            .execution_modes
            .iter()
            .any(|mode| mode == EXECUTION_MODE_PERSISTENT)
        {
            return Err("model does not declare the persistent execution mode".to_string());
        }
        let Some(api) = &self.responses_api else {
            return Err("model has no verified Responses API capability".to_string());
        };
        if !api.supported {
            return Err("model's Responses API capability is not supported".to_string());
        }
        if !api.streaming {
            return Err("model's Responses API capability does not support streaming".to_string());
        }
        if !api.tools {
            return Err("model's Responses API capability does not support tools".to_string());
        }
        if api.state_chaining.is_none() && !api.continuation_loop {
            return Err(
                "model declares no Responses API state chaining or continuation loop".to_string(),
            );
        }
        if api.state_chaining.as_deref() == Some(STATE_CHAINING_PREVIOUS_RESPONSE_ID)
            && !api.store_allowed
            && !api.continuation_loop
        {
            return Err(
                "previous_response_id chaining needs store_allowed or a continuation loop"
                    .to_string(),
            );
        }
        if api
            .verified_at
            .as_deref()
            .is_none_or(|value| value.is_empty())
        {
            return Err("Responses API capability has no live verified_at".to_string());
        }
        Ok(())
    }

    pub fn persistent_state_chaining(&self) -> &'static str {
        match &self.responses_api {
            Some(api)
                if api.state_chaining.as_deref() == Some(STATE_CHAINING_PREVIOUS_RESPONSE_ID)
                    && api.store_allowed =>
            {
                STATE_CHAINING_PREVIOUS_RESPONSE_ID
            }
            _ => STATE_CHAINING_CONTINUATION_LOOP,
        }
    }

    pub fn persistent_store_allowed(&self) -> bool {
        self.responses_api
            .as_ref()
            .is_some_and(|api| api.store_allowed && api.state_chaining.is_some())
    }
}

pub fn default_execution_modes() -> Vec<String> {
    vec![EXECUTION_MODE_STANDARD.to_string()]
}

pub fn persistent_execution_modes() -> Vec<String> {
    vec![
        EXECUTION_MODE_STANDARD.to_string(),
        EXECUTION_MODE_PERSISTENT.to_string(),
    ]
}

pub fn parse_execution_modes(value: &Json, context: &str) -> Result<Vec<String>, String> {
    let Some(field) = value.get("execution_modes") else {
        return Ok(default_execution_modes());
    };
    if matches!(field, Json::Null) {
        return Ok(default_execution_modes());
    }
    let items = field
        .as_array()
        .ok_or_else(|| format!("{context}: execution_modes must be an array"))?;
    let mut modes = Vec::with_capacity(items.len());
    for item in items {
        let Some(mode) = item.as_str() else {
            return Err(format!("{context}: execution_modes items must be strings"));
        };
        if !matches!(mode, EXECUTION_MODE_STANDARD | EXECUTION_MODE_PERSISTENT) {
            return Err(format!(
                "{context}: execution_modes has unknown value {mode}"
            ));
        }
        if modes.iter().any(|existing| existing == mode) {
            return Err(format!("{context}: execution_modes repeats {mode}"));
        }
        modes.push(mode.to_string());
    }
    if modes.is_empty() {
        return Err(format!("{context}: execution_modes must not be empty"));
    }
    Ok(modes)
}

pub fn parse_responses_api(value: &Json, context: &str) -> Result<Option<ResponsesApi>, String> {
    let Some(field) = value.get("responses_api") else {
        return Ok(None);
    };
    if matches!(field, Json::Null) {
        return Ok(None);
    }
    check_keys(
        field,
        &[
            "protocol",
            "supported",
            "state_chaining",
            "continuation_loop",
            "store_allowed",
            "streaming",
            "tools",
            "verified_at",
        ],
        "model.responses_api",
    )?;
    let state_chaining =
        optional_str(field, "state_chaining", "model.responses_api")?.map(str::to_string);
    if let Some(mode) = &state_chaining
        && !matches!(
            mode.as_str(),
            STATE_CHAINING_PREVIOUS_RESPONSE_ID | STATE_CHAINING_CONTINUATION_LOOP
        )
    {
        return Err(format!(
            "{context}: responses_api.state_chaining has unknown value {mode}"
        ));
    }
    Ok(Some(ResponsesApi {
        protocol: required_str(field, "protocol", "model.responses_api")?.to_string(),
        supported: required_bool(field, "supported", "model.responses_api")?,
        state_chaining,
        continuation_loop: required_bool(field, "continuation_loop", "model.responses_api")?,
        store_allowed: required_bool(field, "store_allowed", "model.responses_api")?,
        streaming: required_bool(field, "streaming", "model.responses_api")?,
        tools: required_bool(field, "tools", "model.responses_api")?,
        verified_at: optional_str(field, "verified_at", "model.responses_api")?.map(str::to_string),
    }))
}

pub fn validate_model_capability(kind: &ProviderKind, model: &ModelMetadata) -> Result<(), String> {
    if model.execution_modes.is_empty() {
        return Err(format!(
            "model {} execution_modes must not be empty",
            model.id
        ));
    }
    for mode in &model.execution_modes {
        if !matches!(
            mode.as_str(),
            EXECUTION_MODE_STANDARD | EXECUTION_MODE_PERSISTENT
        ) {
            return Err(format!(
                "model {} has unknown execution mode {mode}",
                model.id
            ));
        }
    }
    if let Some(api) = &model.responses_api {
        if api.protocol != RESPONSES_PROTOCOL {
            return Err(format!(
                "model {} responses_api.protocol must be {RESPONSES_PROTOCOL}",
                model.id
            ));
        }
        if api.supported
            && api
                .verified_at
                .as_deref()
                .is_none_or(|value| value.is_empty())
        {
            return Err(format!(
                "model {} Responses API capability needs verified_at from a live probe",
                model.id
            ));
        }
    }
    if model
        .execution_modes
        .iter()
        .any(|mode| mode == EXECUTION_MODE_PERSISTENT)
    {
        if !kind.supports_responses_api() {
            return Err(format!(
                "model {} cannot enable persistent mode on provider kind {} because it has no Responses API route",
                model.id,
                kind.as_str()
            ));
        }
        model.persistent_reason().map_err(|reason| {
            format!("model {} persistent capability invalid: {reason}", model.id)
        })?;
    }
    Ok(())
}

pub fn hosted_responses_capability(
    kind: ProviderKind,
    tools: bool,
    streaming: bool,
    verified_at: &str,
) -> Option<ResponsesApi> {
    if !kind.supports_responses_api() {
        return None;
    }
    Some(ResponsesApi {
        protocol: RESPONSES_PROTOCOL.to_string(),
        supported: tools && streaming,
        state_chaining: Some(STATE_CHAINING_PREVIOUS_RESPONSE_ID.to_string()),
        continuation_loop: true,
        store_allowed: true,
        streaming,
        tools,
        verified_at: Some(verified_at.to_string()),
    })
}

pub fn live_capability(
    entry: &Json,
    kind: ProviderKind,
    tools: bool,
    verified_at: &str,
) -> Option<ResponsesApi> {
    if !kind.supports_responses_api() {
        return None;
    }
    entry.get("responses_api")?;
    parse_responses_api(entry, "model")
        .ok()
        .flatten()
        .filter(|api| api.supported)
        .map(|mut api| {
            if api.verified_at.as_deref().is_none_or(str::is_empty) {
                api.verified_at = Some(verified_at.to_string());
            }
            api.tools = api.tools && tools;
            api
        })
}

pub fn verified_execution_modes(api: Option<&ResponsesApi>) -> Vec<String> {
    if api.is_some_and(ResponsesApi::supports_persistent) {
        persistent_execution_modes()
    } else {
        default_execution_modes()
    }
}

#[cfg(test)]
#[path = "capability_tests.rs"]
mod tests;
