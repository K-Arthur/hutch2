//! First-run setup: connect a provider, choose the workspace and create the
//! main bot. The routes live in the loopback channel; this module owns the
//! state and the files the rest of the daemon already reads.

pub mod bot;
pub mod catalog;
pub mod options;
pub mod provider;
mod provider_connect;
mod provider_keys;
mod router;
pub mod state;
pub mod workspace;

use crate::json::Json;

#[derive(Clone, Debug)]
pub struct SetupError {
    pub code: &'static str,
    pub status: u16,
    pub message: String,
}

impl SetupError {
    pub fn new(code: &'static str, status: u16, message: impl Into<String>) -> Self {
        Self {
            code,
            status,
            message: message.into(),
        }
    }

    pub fn invalid(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(code, 400, message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(code, 409, message)
    }

    pub fn unavailable(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(code, 502, message)
    }
}

/// Explain a credential-storage failure with the headless file-store option.
pub fn storage_error(error: impl Into<String>) -> SetupError {
    SetupError::unavailable(
        "keychain_unavailable",
        format!(
            "{}. On a headless Linux host set HUTCH_CREDENTIAL_STORE=file to store keys in a 0600 file under app-data/secrets.",
            error.into()
        ),
    )
}

pub fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        text.to_string()
    } else {
        text.replace(secret, "[redacted]")
    }
}

pub fn text<'a>(value: &'a Json, key: &str) -> Result<Option<&'a str>, SetupError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text)),
        Some(_) => Err(SetupError::invalid(
            "invalid_field",
            format!("{key} must be a string"),
        )),
    }
}

pub fn required_text<'a>(value: &'a Json, key: &str) -> Result<&'a str, SetupError> {
    text(value, key)?
        .ok_or_else(|| SetupError::invalid("invalid_field", format!("{key} is required")))
}

pub fn allow_fields(value: &Json, allowed: &[&str]) -> Result<(), SetupError> {
    let object = value.as_object().ok_or_else(|| {
        SetupError::invalid("invalid_field", "the request body must be an object")
    })?;
    for (key, _) in object {
        if !allowed.contains(&key.as_str()) {
            return Err(SetupError::invalid(
                "invalid_field",
                format!("unknown field {key}"),
            ));
        }
    }
    Ok(())
}
