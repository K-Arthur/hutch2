//! Local server model list probes (Ollama tags, LM Studio native, OpenAI models).

use crate::json::Json;
use crate::provider::http::HttpTransport;
use crate::provider::types::{Caching, Pricing, ProviderInfo, ProviderKind};

use super::{LocalModel, get_json, join_url, root_url};

pub(super) fn list_ollama(
    provider: &ProviderInfo,
    transport: &dyn HttpTransport,
) -> Result<Vec<LocalModel>, String> {
    let root = root_url(&provider.api_base);
    let payload = get_json(transport, provider, None, &join_url(&root, "api/tags"))?;
    let entries = payload
        .get("models")
        .and_then(Json::as_array)
        .ok_or_else(|| "Ollama tags response has no models array".to_string())?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let id = entry
                .get("name")
                .and_then(Json::as_str)
                .or_else(|| entry.get("model").and_then(Json::as_str))?;
            let context = entry
                .get("details")
                .and_then(|details| details.get("context_length"))
                .and_then(Json::as_u64)
                .or_else(|| entry.get("context_length").and_then(Json::as_u64))
                .and_then(|value| u32::try_from(value).ok());
            Some(LocalModel {
                id: id.to_string(),
                context_length: context,
                state: None,
            })
        })
        .collect())
}

pub(super) fn lmstudio_native(
    provider: &ProviderInfo,
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Option<Json> {
    if provider.kind != ProviderKind::LmStudio {
        return None;
    }
    let root = root_url(&provider.api_base);
    for path in ["api/v1/models", "api/v0/models"] {
        if let Ok(value) = get_json(transport, provider, secret, &join_url(&root, path)) {
            return Some(value);
        }
    }
    None
}

pub(super) fn list_other(
    provider: &ProviderInfo,
    transport: &dyn HttpTransport,
) -> Result<Vec<LocalModel>, String> {
    let native = lmstudio_native(provider, None, transport);
    let payload = match native {
        Some(value) => value,
        None => get_json(
            transport,
            provider,
            None,
            &join_url(&provider.api_base, "models"),
        )?,
    };
    let entries = payload
        .get("data")
        .and_then(Json::as_array)
        .or_else(|| payload.get("models").and_then(Json::as_array))
        .ok_or_else(|| "local models response has no model array".to_string())?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(Json::as_str)?;
            let context = [
                "context_length",
                "max_context_length",
                "context_window",
                "max_model_len",
            ]
            .iter()
            .find_map(|key| entry.get(key).and_then(Json::as_u64))
            .and_then(|value| u32::try_from(value).ok());
            Some(LocalModel {
                id: id.to_string(),
                context_length: context,
                state: entry
                    .get("state")
                    .and_then(Json::as_str)
                    .map(str::to_string),
            })
        })
        .collect())
}

pub(super) fn unavailable_caching() -> Caching {
    Caching {
        supported: false,
        modes: Vec::new(),
        min_tokens: None,
        cache_read_priced: false,
    }
}

pub(super) fn local_zero_pricing(fetched_at: &str) -> Pricing {
    Pricing {
        currency: "USD".to_string(),
        source: "pinned".to_string(),
        fetched_at: fetched_at.to_string(),
        prompt_per_token: 0.0,
        completion_per_token: 0.0,
        cache_read_per_token: Some(0.0),
        cache_write_per_token: None,
        endpoint: None,
        model_level: true,
    }
}
