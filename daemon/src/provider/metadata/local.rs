use crate::json::Json;
use crate::provider::http::HttpTransport;
use crate::provider::types::*;

use super::local_list::{lmstudio_native, local_zero_pricing, unavailable_caching};
use super::{ModelSpec, get_json, join_url, now, root_url};

pub(super) fn ollama(
    provider: &ProviderInfo,
    specs: &[ModelSpec],
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<Vec<ModelMetadata>, String> {
    let root = root_url(&provider.api_base);
    let payload = get_json(transport, provider, secret, &join_url(&root, "api/tags"))?;
    let entries = payload
        .get("models")
        .and_then(Json::as_array)
        .ok_or_else(|| "Ollama tags response has no models array".to_string())?;
    let fetched_at = now();
    specs
        .iter()
        .map(|spec| {
            let entry = entries
                .iter()
                .find(|entry| {
                    entry.get("name").and_then(Json::as_str) == Some(spec.id.as_str())
                        || entry.get("model").and_then(Json::as_str) == Some(spec.id.as_str())
                })
                .ok_or_else(|| format!("model {} is absent from Ollama", spec.id))?;
            ollama_model(provider, spec, entry, &fetched_at)
        })
        .collect()
}

fn ollama_model(
    _provider: &ProviderInfo,
    spec: &ModelSpec,
    entry: &Json,
    fetched_at: &str,
) -> Result<ModelMetadata, String> {
    let context_length = entry
        .get("details")
        .and_then(|details| details.get("context_length"))
        .and_then(Json::as_u64)
        .or_else(|| entry.get("context_length").and_then(Json::as_u64))
        .ok_or_else(|| {
            format!(
                "Ollama model {} has no live context length; refusing hand-set metadata",
                spec.id
            )
        })?;
    let capabilities: Vec<&str> = entry
        .get("capabilities")
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    let tools = capabilities.contains(&"tools");
    let mut supported_parameters = Vec::new();
    if tools {
        supported_parameters.push("tools".to_string());
    }
    let mut modalities = vec!["text".to_string()];
    if capabilities.contains(&"vision") {
        modalities.push("image".to_string());
        supported_parameters.push("vision".to_string());
    }
    Ok(ModelMetadata {
        id: spec.id.clone(),
        display_name: spec.id.clone(),
        metadata_source: "live".to_string(),
        fetched_at: Some(fetched_at.to_string()),
        context_length: u32::try_from(context_length)
            .map_err(|_| format!("model {} context length is too large", spec.id))?,
        max_output_tokens: u32::try_from(context_length)
            .map_err(|_| format!("model {} max output is too large", spec.id))?,
        hard_limit_tokens: None,
        compaction_trigger_tokens: None,
        output_cap_tokens: None,
        tier: spec.tier,
        pricing: local_zero_pricing(fetched_at),
        supported_parameters,
        modalities,
        caching: unavailable_caching(),
        tool_formats: if tools {
            vec!["openai_functions".to_string()]
        } else {
            vec!["none".to_string()]
        },
        execution_modes: crate::provider::capability::default_execution_modes(),
        responses_api: None,
        ..Default::default()
    })
}

pub(super) fn other(
    provider: &ProviderInfo,
    specs: &[ModelSpec],
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<Vec<ModelMetadata>, String> {
    let native = lmstudio_native(provider, secret, transport);
    let payload = match native {
        Some(value) => value,
        None => get_json(
            transport,
            provider,
            secret,
            &join_url(&provider.api_base, "models"),
        )?,
    };
    let entries = payload
        .get("data")
        .and_then(Json::as_array)
        .or_else(|| payload.get("models").and_then(Json::as_array))
        .ok_or_else(|| "local models response has no model array".to_string())?;
    let fetched_at = now();
    specs
        .iter()
        .map(|spec| {
            let entry = entries
                .iter()
                .find(|entry| entry.get("id").and_then(Json::as_str) == Some(spec.id.as_str()))
                .ok_or_else(|| format!("model {} is absent from the local provider", spec.id))?;
            local_model(provider, spec, entry, &fetched_at)
        })
        .collect()
}

fn local_model(
    _provider: &ProviderInfo,
    spec: &ModelSpec,
    entry: &Json,
    fetched_at: &str,
) -> Result<ModelMetadata, String> {
    let (context_length, max_output_tokens) = local_limits(spec, entry)?;
    let (tools, vision) = local_capabilities(entry);
    let mut modalities = vec!["text".to_string()];
    if vision {
        modalities.push("image".to_string());
    }
    let mut supported_parameters = Vec::new();
    if tools {
        supported_parameters.push("tools".to_string());
    }
    if vision {
        supported_parameters.push("vision".to_string());
    }
    Ok(ModelMetadata {
        id: spec.id.clone(),
        display_name: entry
            .get("name")
            .and_then(Json::as_str)
            .unwrap_or(&spec.id)
            .to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some(fetched_at.to_string()),
        context_length: u32::try_from(context_length)
            .map_err(|_| format!("model {} context length is too large", spec.id))?,
        max_output_tokens: u32::try_from(max_output_tokens)
            .map_err(|_| format!("model {} max output is too large", spec.id))?,
        hard_limit_tokens: None,
        compaction_trigger_tokens: None,
        output_cap_tokens: None,
        tier: spec.tier,
        pricing: local_zero_pricing(fetched_at),
        supported_parameters,
        modalities,
        caching: Caching {
            supported: false,
            modes: Vec::new(),
            min_tokens: None,
            cache_read_priced: false,
        },
        tool_formats: if tools {
            vec!["openai_functions".to_string()]
        } else {
            vec!["none".to_string()]
        },
        execution_modes: crate::provider::capability::default_execution_modes(),
        responses_api: None,
        ..Default::default()
    })
}

fn local_limits(spec: &ModelSpec, entry: &Json) -> Result<(u64, u64), String> {
    let context_length = [
        "context_length",
        "max_context_length",
        "context_window",
        "max_model_len",
    ]
    .iter()
    .find_map(|key| entry.get(key).and_then(Json::as_u64))
    .ok_or_else(|| {
        format!(
            "local model {} has no live context length; refusing hand-set metadata",
            spec.id
        )
    })?;
    let max_output_tokens = [
        "max_output_tokens",
        "max_tokens",
        "max_completion_tokens",
        "max_model_len",
    ]
    .iter()
    .find_map(|key| entry.get(key).and_then(Json::as_u64))
    .unwrap_or(context_length);
    Ok((context_length, max_output_tokens))
}

fn local_capabilities(entry: &Json) -> (bool, bool) {
    let capabilities: Vec<&str> = entry
        .get("capabilities")
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    let parameters: Vec<&str> = entry
        .get("supported_parameters")
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    let kind = entry.get("type").and_then(Json::as_str).unwrap_or("");
    let tools = capabilities.contains(&"tools") || parameters.contains(&"tools");
    let vision = capabilities.contains(&"vision")
        || capabilities.contains(&"image")
        || kind.contains("vision")
        || kind == "vlm";
    (tools, vision)
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
