//! Small typed JSON field helpers for generation requests.

use crate::json::Json;
use crate::media::RouteError;
use crate::media::util::error;

pub(super) fn required_str(body: &Json, key: &str) -> Result<String, RouteError> {
    body.get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| error(400, "invalid_field", format!("{key} is required")))
}

pub(super) fn optional_str<'a>(body: &'a Json, key: &str) -> Result<Option<&'a str>, RouteError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text)),
        Some(_) => Err(error(
            400,
            "invalid_field",
            format!("{key} must be a string or null"),
        )),
    }
}

pub(super) fn bounded_optional(
    body: &Json,
    key: &str,
    max: usize,
) -> Result<Option<String>, RouteError> {
    match optional_str(body, key)? {
        None => Ok(None),
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if trimmed.chars().count() > max || trimmed.chars().any(|ch| ch.is_control()) {
                return Err(error(
                    400,
                    "invalid_field",
                    format!("{key} is malformed or too long"),
                ));
            }
            Ok(Some(trimmed.to_string()))
        }
    }
}

pub(super) fn optional_u64(body: &Json, key: &str) -> Result<Option<u64>, RouteError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(item) => item.as_u64().map(Some).ok_or_else(|| {
            error(
                400,
                "invalid_field",
                format!("{key} must be a non-negative integer"),
            )
        }),
    }
}

pub(super) fn optional_bool(body: &Json, key: &str) -> Result<Option<bool>, RouteError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(error(
            400,
            "invalid_field",
            format!("{key} must be a boolean"),
        )),
    }
}
