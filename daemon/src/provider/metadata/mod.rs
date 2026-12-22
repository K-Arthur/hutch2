use crate::json::{self, Json};
use crate::time::now_rfc3339;

use super::credentials::CredentialStore;
use super::http::{HttpRequest, HttpTransport};
use super::types::*;

pub mod directory;
mod hosted;
mod local;
mod openrouter;
mod rate_sheet;

pub use openrouter::{
    fetch_openrouter_endpoint_rates, fetch_openrouter_endpoint_rates_with_secret,
};

/// Fetch the live rate sheet's cache-write price for a provider/model, when
/// that provider is priced through the rate sheet. A missing entry is `None`.
pub fn fetch_cache_write_rate(
    provider: &ProviderInfo,
    model: &str,
    transport: &dyn HttpTransport,
) -> Result<Option<f64>, String> {
    let catalogs: &'static [&'static str] = match crate::provider::directory::entry_for(provider) {
        Some(entry) => match entry.prices {
            crate::provider::directory::PriceSource::RateSheet(catalogs) => catalogs,
            _ if provider.kind == ProviderKind::Anthropic => &["anthropic"],
            _ => return Ok(None),
        },
        None if provider.kind == ProviderKind::Anthropic => &["anthropic"],
        None => return Ok(None),
    };
    let sheet = rate_sheet::fetch(transport)?;
    let Some(entry) = rate_sheet::lookup(&sheet, catalogs, model) else {
        return Ok(None);
    };
    rate_sheet::cache_write_per_token(model, entry)
}

#[derive(Clone, Debug)]
pub struct ModelSpec {
    pub id: String,
    pub tier: Tier,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalModel {
    pub id: String,
    pub context_length: Option<u32>,
    pub state: Option<String>,
}

pub fn list_local_models(
    provider: &ProviderInfo,
    transport: &dyn HttpTransport,
) -> Result<Vec<LocalModel>, String> {
    if !provider.kind.is_local() {
        return Err(format!("provider {} is not a local provider", provider.id));
    }
    match provider.kind {
        ProviderKind::Ollama => local::list_ollama(provider, transport),
        _ => local::list_other(provider, transport),
    }
}

#[derive(Clone, Debug)]
pub struct EndpointRate {
    pub provider_name: String,
    pub service_tier: Option<String>,
    pub prompt_per_token: f64,
    pub completion_per_token: f64,
    pub cache_read_per_token: Option<f64>,
}

pub fn fetch_models(
    provider: &ProviderInfo,
    specs: &[ModelSpec],
    transport: &dyn HttpTransport,
    credentials: &dyn CredentialStore,
) -> Result<Vec<ModelMetadata>, String> {
    if specs.is_empty() {
        return Err("provider fetch needs at least one --model".to_string());
    }
    let secret = resolve_secret(provider, credentials)?;
    if let Some(entry) = super::directory::entry_for(provider)
        && provider.kind != ProviderKind::OpenRouter
    {
        return directory::models(provider, entry, specs, secret.as_deref(), transport);
    }
    match provider.kind {
        ProviderKind::OpenRouter => {
            openrouter::models(provider, specs, secret.as_deref(), transport)
        }
        ProviderKind::Anthropic | ProviderKind::OpenAi => {
            hosted::models(provider, specs, secret.as_deref(), transport)
        }
        ProviderKind::Ollama => local::ollama(provider, specs, secret.as_deref(), transport),
        ProviderKind::LmStudio | ProviderKind::Local | ProviderKind::Other => {
            local::other(provider, specs, secret.as_deref(), transport)
        }
    }
}

pub fn resolve_secret(
    provider: &ProviderInfo,
    credentials: &dyn CredentialStore,
) -> Result<Option<String>, String> {
    if provider.auth.method == AuthMethod::None {
        return Ok(None);
    }
    credentials
        .provider_key_resolve(&provider.auth.credential_ref)
        .map(Some)
}

pub(crate) fn auth_headers(provider: &ProviderInfo, secret: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
    match provider.kind {
        ProviderKind::Anthropic => {
            if let Some(secret) = secret {
                headers.push(("x-api-key".to_string(), secret.to_string()));
                headers.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
            }
        }
        _ => {
            if let Some(secret) = secret {
                headers.push(("Authorization".to_string(), format!("Bearer {secret}")));
            }
        }
    }
    headers
}

pub(crate) fn get_json(
    transport: &dyn HttpTransport,
    provider: &ProviderInfo,
    secret: Option<&str>,
    url: &str,
) -> Result<Json, String> {
    let mut headers = auth_headers(provider, secret);
    let session = format!("setup-{}", provider.id);
    headers.extend(super::directory::request_headers(provider, &session));
    let response = transport.send(&HttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers,
        body: None,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(provider_http_error(response.status, &response.body));
    }
    json::parse(&response.body)
        .map_err(|error| format!("provider returned invalid JSON from {url}: {error}"))
}

pub(crate) fn provider_http_error(status: u16, body: &str) -> String {
    let message = json::parse(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| {
                    error
                        .get("message")
                        .and_then(Json::as_str)
                        .or_else(|| error.as_str())
                })
                .or_else(|| value.get("message").and_then(Json::as_str))
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.trim().chars().take(200).collect());
    format!("provider returned HTTP {status}: {message}")
}

pub(crate) fn billing_error(status: u16, lower_body: &str) -> bool {
    if status == 402 {
        return true;
    }
    if !matches!(status, 400 | 403 | 422 | 429) {
        return false;
    }
    [
        "insufficient",
        "quota",
        "billing",
        "credit",
        "balance",
        "payment",
        "spend limit",
        "budget exceeded",
        "allowance",
    ]
    .iter()
    .any(|marker| lower_body.contains(marker))
}

pub(crate) fn join_url(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

pub(super) fn root_url(api_base: &str) -> String {
    api_base
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .to_string()
}

pub(super) fn now() -> String {
    now_rfc3339()
}

pub(super) fn number(value: &Json, key: &str) -> Option<f64> {
    match value.get(key)? {
        Json::Int(number) => Some(*number as f64),
        Json::Float(number) if number.is_finite() => Some(*number),
        Json::String(text) => text.parse().ok(),
        _ => None,
    }
}
