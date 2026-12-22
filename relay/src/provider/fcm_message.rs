//! FCM service-account parsing, token response parsing and message shape.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::jwt::base64url;
use crate::provider::PushMeta;
use crate::seal::RoutingClaims;

pub(super) struct ServiceAccount {
    pub(super) client_email: String,
    pub(super) private_key: String,
}

pub(super) fn parse_service_account(text: &str) -> Result<ServiceAccount, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| "the FCM service account is not JSON".to_string())?;
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .ok_or_else(|| format!("the FCM service account has no {name}"))
    };
    let client_email = field("client_email")?;
    if !client_email.contains('@') || client_email.len() > 320 {
        return Err("the FCM client_email is invalid".to_string());
    }
    let private_key = field("private_key")?;
    if !private_key.contains("PRIVATE KEY") {
        return Err("the FCM private_key is not a PEM key".to_string());
    }
    Ok(ServiceAccount {
        client_email,
        private_key,
    })
}

pub(super) fn parse_token_response(body: &[u8]) -> Result<(String, Instant), String> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| "the FCM token response is not JSON".to_string())?;
    let token = value
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| "the FCM token response has no access_token".to_string())?;
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(3600);
    let usable = expires_in.saturating_sub(60).max(1);
    Ok((
        token.to_string(),
        Instant::now() + Duration::from_secs(usable),
    ))
}

pub(super) fn message_body(
    claims: &RoutingClaims,
    ciphertext: &[u8],
    meta: &PushMeta,
) -> Result<Vec<u8>, String> {
    let mut data = serde_json::Map::new();
    data.insert("kind".to_string(), json!("hutch_relay"));
    data.insert("encoding".to_string(), json!("aes128gcm"));
    data.insert("body".to_string(), json!(base64url(ciphertext)));
    if let Some(topic) = &meta.topic {
        data.insert("topic".to_string(), json!(topic));
    }
    let mut android = serde_json::Map::new();
    android.insert("priority".to_string(), json!("high"));
    android.insert("ttl".to_string(), json!(format!("{}s", meta.ttl_seconds)));
    if let Some(topic) = &meta.topic {
        android.insert("collapse_key".to_string(), json!(topic));
    }
    let message = json!({
        "message": {
            "token": claims.device_token,
            "data": Value::Object(data),
            "android": Value::Object(android),
        }
    });
    serde_json::to_vec(&message).map_err(|_| "cannot encode the FCM message".to_string())
}
