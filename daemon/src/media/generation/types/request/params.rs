//! Model, prompt and idempotency parsing for generation requests.

use crate::json::Json;
use crate::media::RouteError;
use crate::media::providers;
use crate::media::util::error;

use super::super::{MAX_PROMPT_CHARS, Operation};
use super::helpers::optional_str;
use super::validation::validate_prompt;

pub(super) fn parse_model(
    body: &Json,
    provider: &'static providers::MediaProvider,
) -> Result<Option<String>, RouteError> {
    let model = optional_str(body, "model")?.map(|value| value.trim().to_string());
    if provider.model_source != providers::ModelSource::Workflow
        && model.as_deref().is_none_or(|value| value.is_empty())
    {
        return Err(error(
            400,
            "model_required",
            format!("{} needs an explicit model id", provider.display_name),
        ));
    }
    if let Some(model) = &model
        && (model.len() > 200
            || model
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace()))
    {
        return Err(error(400, "invalid_model", "model id is malformed"));
    }
    Ok(model)
}

pub(super) fn parse_prompt(body: &Json, operation: Operation) -> Result<String, RouteError> {
    let prompt_source = optional_str(body, "text")?.or(optional_str(body, "prompt")?);
    let prompt = prompt_source.unwrap_or_default().trim().to_string();
    if prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(error(
            400,
            "prompt_too_long",
            format!("prompt exceeds {MAX_PROMPT_CHARS} characters"),
        ));
    }
    validate_prompt(operation, &prompt, body)?;
    Ok(prompt)
}

pub(super) fn parse_idempotency(body: &Json) -> Result<Option<String>, RouteError> {
    let key = optional_str(body, "idempotency_key")?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if let Some(key) = &key
        && (key.len() > 128 || key.chars().any(|ch| ch.is_control() || ch.is_whitespace()))
    {
        return Err(error(
            400,
            "invalid_idempotency_key",
            "idempotency key is malformed",
        ));
    }
    Ok(key)
}
