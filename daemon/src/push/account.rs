//! Firebase service-account JSON parsing and validation. Errors name the
//! field only and never echo key material.

use crate::json::{self, Json};

pub const DEFAULT_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
const MAX_KEY_LEN: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct ServiceAccount {
    pub project_id: String,
    pub client_email: String,
    pub private_key: String,
    pub token_uri: String,
}

impl ServiceAccount {
    pub fn parse(text: &str) -> Result<Self, String> {
        let value = json::parse(text)
            .map_err(|_| "the FCM service account is not valid JSON".to_string())?;
        if value.as_object().is_none() {
            return Err("the FCM service account must be a JSON object".to_string());
        }
        let project_id = required(&value, "project_id")?;
        validate_project_id(&project_id)?;
        let client_email = required(&value, "client_email")?;
        validate_email(&client_email)?;
        let private_key = required(&value, "private_key")?;
        validate_private_key(&private_key)?;
        let token_uri = match value.get("token_uri").and_then(Json::as_str) {
            Some(uri) => uri.to_string(),
            None => DEFAULT_TOKEN_URI.to_string(),
        };
        if token_uri != DEFAULT_TOKEN_URI {
            return Err(
                "the FCM service account token_uri must be the Google OAuth2 token endpoint"
                    .to_string(),
            );
        }
        Ok(Self {
            project_id,
            client_email,
            private_key,
            token_uri,
        })
    }
}

fn required(value: &Json, field: &str) -> Result<String, String> {
    let text = value
        .get(field)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("the FCM service account is missing {field}"))?;
    if text.is_empty() {
        return Err(format!("the FCM service account {field} is empty"));
    }
    Ok(text.to_string())
}

fn validate_project_id(value: &str) -> Result<(), String> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if valid {
        Ok(())
    } else {
        Err("the FCM project_id is not a valid project identifier".to_string())
    }
}

fn validate_email(value: &str) -> Result<(), String> {
    let valid = value.len() <= 320
        && value.contains('@')
        && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte));
    if valid {
        Ok(())
    } else {
        Err("the FCM client_email is not a valid service-account email".to_string())
    }
}

fn validate_private_key(value: &str) -> Result<(), String> {
    let has_header = value.contains("BEGIN PRIVATE KEY") || value.contains("BEGIN RSA PRIVATE KEY");
    let valid = has_header && value.len() <= MAX_KEY_LEN && !value.contains('\0');
    if valid {
        Ok(())
    } else {
        Err("the FCM service account private_key is not a PEM RSA key".to_string())
    }
}
