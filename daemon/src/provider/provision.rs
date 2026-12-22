use std::path::Path;

use crate::json::{self, Json};

use super::credentials::CredentialStore;
use super::http::{HttpRequest, HttpTransport};
use super::metadata::{join_url, provider_http_error};
use super::store_config;
use super::types::{BotKey, ProviderKind, ProviderRecord};

#[allow(clippy::too_many_arguments)]
pub fn provision_bot_key(
    app_data: &Path,
    provider_id: &str,
    bot_id: &str,
    limit_usd: f64,
    management_ref: &str,
    hutch_cap_usd: Option<f64>,
    transport: &dyn HttpTransport,
    credentials: &dyn CredentialStore,
) -> Result<BotKey, String> {
    validate_request(provider_id, bot_id, limit_usd, hutch_cap_usd)?;
    let mut record =
        store_config::load_provider_file(&store_config::provider_path(app_data, provider_id))?;
    if record.provider.kind != ProviderKind::OpenRouter {
        return Err(format!(
            "provider {provider_id} is not an OpenRouter account; provisioning keys are OpenRouter-only"
        ));
    }
    if record.bot_key(bot_id).is_some() {
        return Err(format!(
            "bot {bot_id} already has a provisioning key on {provider_id}"
        ));
    }
    let management = credentials.provider_key_resolve(management_ref)?;
    let body = Json::object(vec![
        (
            "name",
            Json::string(format!("hutch:{provider_id}:{bot_id}")),
        ),
        ("limit", Json::from(limit_usd)),
    ]);
    let payload = post_keys(&record, &management, &body.to_string(), transport)?;
    let secret = find_string(&payload, "key")
        .ok_or_else(|| "the provider key response did not contain a key".to_string())?;
    let key_ref = format!(
        "keychain:{}/{provider_id}/{bot_id}",
        crate::setup::catalog::keychain_service()
    );
    credentials.provider_key_store(&key_ref, &secret)?;
    let key = BotKey {
        bot_id: bot_id.to_string(),
        key_ref,
        provider_spend_limit_usd: limit_usd,
        limit_enforced_by: "provider".to_string(),
        hutch_cap_usd,
    };
    record.bot_keys.push(key.clone());
    store_config::write_provider_record(app_data, &record)?;
    Ok(key)
}

fn validate_request(
    provider_id: &str,
    bot_id: &str,
    limit_usd: f64,
    hutch_cap_usd: Option<f64>,
) -> Result<(), String> {
    if provider_id.is_empty() || bot_id.is_empty() {
        return Err("provider-id and bot-id must not be empty".to_string());
    }
    if provider_id.contains('/') || bot_id.contains('/') {
        return Err("provider-id and bot-id may not contain '/'".to_string());
    }
    if !limit_usd.is_finite() || limit_usd < 0.0 {
        return Err("limit must be a non-negative USD amount".to_string());
    }
    if let Some(cap) = hutch_cap_usd
        && (!cap.is_finite() || cap < 0.0)
    {
        return Err("hutch-cap must be a non-negative USD amount".to_string());
    }
    Ok(())
}

fn post_keys(
    record: &ProviderRecord,
    management: &str,
    body: &str,
    transport: &dyn HttpTransport,
) -> Result<Json, String> {
    let response = transport.send(&HttpRequest {
        method: "POST".to_string(),
        url: join_url(&record.provider.api_base, "keys"),
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Authorization".to_string(), format!("Bearer {management}")),
        ],
        body: Some(body.to_string()),
    })?;
    if !(200..300).contains(&response.status) {
        return Err(provider_http_error(response.status, &response.body));
    }
    json::parse(&response.body)
        .map_err(|error| format!("the provider key response was not JSON: {error}"))
}

fn find_string(value: &Json, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .or_else(|| {
            value
                .get("data")
                .and_then(|data| data.get(key))
                .and_then(Json::as_str)
        })
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_refs_cannot_break_the_keychain_reference_shape() {
        assert!(validate_request("openrouter", "bot/a", 1.0, None).is_err());
        assert!(validate_request("openrouter", "default", -1.0, None).is_err());
        assert!(validate_request("openrouter", "default", 1.0, Some(-1.0)).is_err());
        assert!(validate_request("openrouter", "default", 1.0, Some(0.5)).is_ok());
    }
}
