//! Daemon-side relay client: registration and the opaque push send, with no
//! Apple or Google credential held here.

use std::path::Path;
use std::sync::Arc;

use crate::json::{self, Json};
use crate::provider::{BinaryHttpRequest, HttpRequest, HttpTransport};

use super::relay_registration::{RelayRegistration, parse_registration};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelaySettings {
    pub base_url: String,
    pub registration_token: Option<String>,
    pub app: String,
    pub environment: String,
}

impl RelaySettings {
    /// Read `<app-data>/relay.json` when present, else the environment.
    pub fn from_app_data(app_data: &Path) -> Option<Self> {
        let path = app_data.join("relay.json");
        let text = std::fs::read_to_string(&path).ok()?;
        let value = json::parse(&text).ok()?;
        let base_url = value
            .get("base_url")
            .and_then(Json::as_str)?
            .trim()
            .trim_end_matches('/')
            .to_string();
        if base_url.is_empty() {
            return None;
        }
        let registration_token = value
            .get("registration_token")
            .and_then(Json::as_str)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let app = value
            .get("app")
            .and_then(Json::as_str)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "com.hutch.pushproof".to_string());
        let environment = value
            .get("environment")
            .and_then(Json::as_str)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "prod".to_string());
        Some(Self {
            base_url,
            registration_token,
            app,
            environment,
        })
    }

    /// Read the relay configuration from the process environment.
    pub fn from_env() -> Option<Self> {
        let base_url = std::env::var("HUTCH_RELAY_URL").ok()?;
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return None;
        }
        let registration_token = std::env::var("HUTCH_RELAY_TOKEN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let app = std::env::var("HUTCH_RELAY_APP")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "com.hutch.pushproof".to_string());
        let environment = std::env::var("HUTCH_RELAY_ENVIRONMENT")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "prod".to_string());
        Some(Self {
            base_url,
            registration_token,
            app,
            environment,
        })
    }

    fn validate(&self) -> Result<(), String> {
        if !(self.base_url.starts_with("http://") || self.base_url.starts_with("https://"))
            || self.base_url.len() > 2048
            || self
                .base_url
                .bytes()
                .any(|byte| !(0x21..=0x7e).contains(&byte))
        {
            return Err("the relay URL is malformed".to_string());
        }
        if self.app.is_empty()
            || self.app.len() > 128
            || self.environment.is_empty()
            || self.environment.len() > 32
        {
            return Err("the relay app or environment is malformed".to_string());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayPushResult {
    Ok,
    Gone,
    Failed(String),
}

pub struct RelayClient {
    transport: Arc<dyn HttpTransport>,
    settings: Option<RelaySettings>,
}

impl RelayClient {
    pub fn new(transport: Arc<dyn HttpTransport>, settings: Option<RelaySettings>) -> Self {
        Self {
            transport,
            settings,
        }
    }

    pub fn settings(&self) -> Option<&RelaySettings> {
        self.settings.as_ref()
    }

    pub fn register(
        &self,
        provider: &str,
        subscription_id: &str,
        device_token: &str,
    ) -> Result<RelayRegistration, String> {
        let settings = self
            .settings
            .as_ref()
            .ok_or_else(|| "the relay is not configured".to_string())?;
        settings.validate()?;
        let request = register_request(settings, provider, subscription_id, device_token);
        let response = self
            .transport
            .send(&request)
            .map_err(|_| "the relay registration request failed".to_string())?;
        if response.status != 201 && response.status != 200 {
            return Err(format!(
                "the relay refused registration with HTTP {}",
                response.status
            ));
        }
        parse_registration(&response.body)
    }

    pub fn push(
        &self,
        endpoint: &str,
        ciphertext: &[u8],
        topic: &str,
        ttl_seconds: u64,
    ) -> RelayPushResult {
        let request = BinaryHttpRequest {
            method: "POST".to_string(),
            url: endpoint.to_string(),
            headers: vec![
                (
                    "Content-Type".to_string(),
                    "application/octet-stream".to_string(),
                ),
                ("Content-Encoding".to_string(), "aes128gcm".to_string()),
                ("TTL".to_string(), ttl_seconds.to_string()),
                ("Urgency".to_string(), "high".to_string()),
                ("Topic".to_string(), topic.to_string()),
            ],
            body: ciphertext.to_vec(),
        };
        match self.transport.send_bytes(&request) {
            Ok(response) if (200..=204).contains(&response.status) => RelayPushResult::Ok,
            Ok(response) if response.status == 404 || response.status == 410 => {
                RelayPushResult::Gone
            }
            Ok(response) => {
                RelayPushResult::Failed(format!("relay push failed with HTTP {}", response.status))
            }
            Err(_) => RelayPushResult::Failed("the relay push request failed".to_string()),
        }
    }
}

fn register_request(
    settings: &RelaySettings,
    provider: &str,
    subscription_id: &str,
    device_token: &str,
) -> HttpRequest {
    let body = Json::object(vec![
        ("provider", Json::string(provider)),
        ("app", Json::string(&settings.app)),
        ("environment", Json::string(&settings.environment)),
        ("subscription_id", Json::string(subscription_id)),
        ("device_token", Json::string(device_token)),
    ])
    .to_string();
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(token) = &settings.registration_token {
        headers.push(("Authorization".to_string(), format!("Bearer {token}")));
    }
    HttpRequest {
        method: "POST".to_string(),
        url: format!("{}/v1/register", settings.base_url),
        headers,
        body: Some(body),
    }
}
