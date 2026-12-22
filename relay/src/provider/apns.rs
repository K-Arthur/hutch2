//! APNs token-auth forwarding with the fixed generic fallback alert.
//!
//! The alert says only "New notification" and sets `mutable-content`; the
//! opaque ciphertext sits in a custom key for the notification extension.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::client::{HttpRequest, HttpTransport};
use crate::config::ResolvedApns;
use crate::jwt::{base64url, sign_es256};
use crate::metrics::PushOutcome;
use crate::provider::PushMeta;
use crate::provider::now_epoch_seconds;
use crate::seal::RoutingClaims;

const TOKEN_LIFETIME: Duration = Duration::from_secs(50 * 60);

pub struct ApnsClient {
    config: ResolvedApns,
    transport: Arc<dyn HttpTransport>,
    token: Mutex<Option<(String, Instant)>>,
}

impl ApnsClient {
    pub fn new(config: ResolvedApns, transport: Arc<dyn HttpTransport>) -> Self {
        Self {
            config,
            transport,
            token: Mutex::new(None),
        }
    }

    pub fn config(&self) -> &ResolvedApns {
        &self.config
    }

    pub fn send(
        &self,
        claims: &RoutingClaims,
        ciphertext: &[u8],
        meta: &PushMeta,
    ) -> Result<PushOutcome, String> {
        let token = self.provider_token()?;
        let request = HttpRequest {
            method: "POST".to_string(),
            url: format!("{}/3/device/{}", self.config.base_url, claims.device_token),
            headers: self.headers(token, meta),
            body: notification_body(ciphertext)?,
        };
        let response = self.transport.send(&request)?;
        self.map_response(response.status, &response.body)
    }

    fn headers(&self, token: String, meta: &PushMeta) -> Vec<(String, String)> {
        let now = now_epoch_seconds();
        let mut headers = vec![
            ("authorization".to_string(), format!("bearer {token}")),
            ("apns-topic".to_string(), self.config.app.clone()),
            ("apns-push-type".to_string(), "alert".to_string()),
            ("apns-priority".to_string(), "10".to_string()),
            (
                "apns-expiration".to_string(),
                now.saturating_add(meta.ttl_seconds).to_string(),
            ),
            ("content-type".to_string(), "application/json".to_string()),
        ];
        if let Some(topic) = &meta.topic {
            headers.push(("apns-collapse-id".to_string(), topic.clone()));
        }
        headers
    }

    fn map_response(&self, status: u16, body: &[u8]) -> Result<PushOutcome, String> {
        match status {
            200 => Ok(PushOutcome::Ok),
            410 => Ok(PushOutcome::Gone),
            400 => {
                let outcome = map_bad_request(body);
                if outcome == Err(BadRequest::ExpiredToken) {
                    self.invalidate();
                    Err("APNs rejected the provider token (HTTP 400)".to_string())
                } else if outcome == Err(BadRequest::Other) {
                    Err("APNs rejected the request (HTTP 400)".to_string())
                } else {
                    Ok(PushOutcome::Gone)
                }
            }
            403 => {
                self.invalidate();
                Err("APNs rejected the provider token (HTTP 403)".to_string())
            }
            other => Err(format!("APNs send failed with HTTP {other}")),
        }
    }

    fn provider_token(&self) -> Result<String, String> {
        let now = Instant::now();
        if let Ok(guard) = self.token.lock()
            && let Some((token, expires_at)) = guard.as_ref()
            && now < *expires_at
        {
            return Ok(token.clone());
        }
        let token = sign_es256(
            &self.config.private_key,
            &self.config.key_id,
            &self.config.team_id,
            now_epoch_seconds(),
        )?;
        let mut guard = self
            .token
            .lock()
            .map_err(|_| "the APNs token cache is unavailable".to_string())?;
        *guard = Some((token.clone(), Instant::now() + TOKEN_LIFETIME));
        Ok(token)
    }

    fn invalidate(&self) {
        if let Ok(mut guard) = self.token.lock() {
            *guard = None;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BadRequest {
    ExpiredToken,
    Other,
}

fn map_bad_request(body: &[u8]) -> Result<(), BadRequest> {
    let reason = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    match reason.as_str() {
        "BadDeviceToken" | "DeviceTokenNotForTopic" | "Unregistered" => Ok(()),
        "ExpiredProviderToken" | "InvalidProviderToken" => Err(BadRequest::ExpiredToken),
        _ => Err(BadRequest::Other),
    }
}

fn notification_body(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    let payload = serde_json::json!({
        "aps": {
            "alert": {"title": "Hutch", "body": "New notification"},
            "mutable-content": 1,
            "sound": "default",
        },
        "hutch": {
            "v": 1,
            "encoding": "aes128gcm",
            "body": base64url(ciphertext),
        }
    });
    serde_json::to_vec(&payload).map_err(|_| "cannot encode the APNs payload".to_string())
}
