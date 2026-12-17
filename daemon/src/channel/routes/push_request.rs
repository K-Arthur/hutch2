//! Request parsing and error mapping for the `/v1/push` extension routes.

use std::net::TcpStream;

use crate::json::Json;
use crate::push::DeviceError;

use super::super::problem::Problem;
use super::respond_problem;

const DEFAULT_PROOF_SUMMARY: &str = "Push proof approval";

pub(super) fn parse_registration(
    request: &crate::channel::http::Request,
) -> Result<(String, String), Problem> {
    let body = parse_object(request)?;
    for (field, _) in body.as_object().expect("object") {
        if !matches!(field.as_str(), "platform" | "token") {
            return Err(Problem::new(
                "unknown_field",
                format!("unknown field {field}"),
            ));
        }
    }
    let platform = body
        .get("platform")
        .and_then(Json::as_str)
        .ok_or_else(|| Problem::new("invalid_push_device", "platform is required"))?;
    let token = body
        .get("token")
        .and_then(Json::as_str)
        .ok_or_else(|| Problem::new("invalid_push_device", "token is required"))?;
    Ok((platform.to_string(), token.to_string()))
}

pub(super) fn parse_trigger(
    request: &crate::channel::http::Request,
) -> Result<(String, String), Problem> {
    let key = request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8)
        .map(str::to_string)
        .ok_or_else(|| Problem::new("idempotency_key_required", "Idempotency-Key is required"))?;
    let summary = parse_summary(request)?;
    Ok((key, summary))
}

fn parse_object(request: &crate::channel::http::Request) -> Result<Json, Problem> {
    request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))
        .and_then(|body| {
            if body.as_object().is_some() {
                Ok(body)
            } else {
                Err(Problem::new("invalid_body", "the body must be an object"))
            }
        })
}

fn parse_summary(request: &crate::channel::http::Request) -> Result<String, Problem> {
    if request.body.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Ok(DEFAULT_PROOF_SUMMARY.to_string());
    }
    let body = parse_object(request)?;
    for (field, _) in body.as_object().expect("object") {
        if field != "summary" {
            return Err(Problem::new(
                "unknown_field",
                format!("unknown field {field}"),
            ));
        }
    }
    let summary = match body.get("summary") {
        None | Some(Json::Null) => return Ok(DEFAULT_PROOF_SUMMARY.to_string()),
        Some(value) => value
            .as_str()
            .ok_or_else(|| Problem::new("invalid_summary", "summary must be a string"))?
            .trim()
            .to_string(),
    };
    if summary.is_empty() {
        return Ok(DEFAULT_PROOF_SUMMARY.to_string());
    }
    if summary.chars().count() > 200 {
        return Err(Problem::new(
            "invalid_summary",
            "summary is longer than 200 characters",
        ));
    }
    if summary.chars().any(char::is_control) {
        return Err(Problem::new(
            "invalid_summary",
            "summary contains control characters",
        ));
    }
    Ok(summary)
}

pub(super) fn respond_device_error(stream: &mut TcpStream, error: DeviceError) {
    match error {
        DeviceError::InvalidToken(message) => {
            respond_problem(stream, 400, Problem::new("invalid_device_token", message));
        }
        DeviceError::UnsupportedPlatform(message) => {
            respond_problem(
                stream,
                400,
                Problem::new("unsupported_push_platform", message),
            );
        }
        DeviceError::InvalidPublicKey(message) => {
            respond_problem(stream, 400, Problem::new("invalid_public_key", message));
        }
        DeviceError::InvalidName(message) => {
            respond_problem(stream, 400, Problem::new("invalid_device_name", message));
        }
        DeviceError::Unavailable(message) => {
            respond_problem(
                stream,
                503,
                Problem::new("push_registry_unavailable", message),
            );
        }
    }
}

pub(super) fn method_not_allowed(stream: &mut TcpStream, allowed: &str) -> Result<(), String> {
    respond_problem(
        stream,
        405,
        Problem::new("method_not_allowed", format!("use {allowed}")),
    );
    Ok(())
}
