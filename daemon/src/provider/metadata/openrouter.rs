use crate::json::Json;
use crate::provider::credentials::CredentialStore;
use crate::provider::http::HttpTransport;
use crate::provider::types::*;

use super::{EndpointRate, ModelSpec, get_json, join_url, now, number, resolve_secret};
use pricing::openrouter_pricing;

mod pricing;

pub(super) fn models(
    provider: &ProviderInfo,
    specs: &[ModelSpec],
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<Vec<ModelMetadata>, String> {
    let payload = get_json(
        transport,
        provider,
        secret,
        &join_url(&provider.api_base, "models"),
    )?;
    let entries = payload
        .get("data")
        .and_then(Json::as_array)
        .ok_or_else(|| "OpenRouter models response has no data array".to_string())?;
    let mut models = Vec::new();
    for spec in specs {
        let entry = entries
            .iter()
            .find(|entry| entry.get("id").and_then(Json::as_str) == Some(spec.id.as_str()))
            .ok_or_else(|| format!("model {} is absent from the OpenRouter models API", spec.id))?;
        let endpoints = openrouter_endpoints(provider, secret, &spec.id, transport).ok();
        models.push(openrouter_model(spec, entry, endpoints.as_deref(), &now())?);
    }
    Ok(models)
}

fn openrouter_model(
    spec: &ModelSpec,
    entry: &Json,
    endpoints: Option<&[Json]>,
    fetched_at: &str,
) -> Result<ModelMetadata, String> {
    let context_length = entry
        .get("context_length")
        .and_then(Json::as_u64)
        .ok_or_else(|| format!("model {} has no live context_length", spec.id))?;
    let max_output_tokens = entry
        .get("top_provider")
        .and_then(|top| top.get("max_completion_tokens"))
        .and_then(Json::as_u64)
        .or_else(|| entry.get("max_output_tokens").and_then(Json::as_u64))
        .ok_or_else(|| format!("model {} has no live max output token count", spec.id))?;
    let pricing = entry
        .get("pricing")
        .ok_or_else(|| format!("model {} has no live pricing", spec.id))?;
    let prompt = number(pricing, "prompt")
        .ok_or_else(|| format!("model {} has no live prompt price", spec.id))?;
    let completion = number(pricing, "completion")
        .ok_or_else(|| format!("model {} has no live completion price", spec.id))?;
    let cache_read = number(pricing, "input_cache_read");
    let supported_parameters = openrouter_parameters(entry);
    let modalities = openrouter_modalities(entry);
    let caching = endpoint_caching(endpoints, cache_read.is_some());
    let tool_formats = openrouter_tool_formats(&supported_parameters);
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
        pricing: openrouter_pricing(fetched_at, prompt, completion, cache_read),
        supported_parameters,
        modalities,
        caching,
        tool_formats,
        execution_modes: crate::provider::capability::default_execution_modes(),
        responses_api: None,
        ..Default::default()
    })
}

fn openrouter_tool_formats(parameters: &[String]) -> Vec<String> {
    if parameters.iter().any(|value| value == "tools") {
        vec!["openrouter_tools".to_string()]
    } else {
        vec!["none".to_string()]
    }
}

fn openrouter_parameters(entry: &Json) -> Vec<String> {
    let raw = entry
        .get("supported_parameters")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    let mut out = Vec::new();
    let mut add = |name: &str| {
        if !out.iter().any(|value| value == name) {
            out.push(name.to_string());
        }
    };
    for item in raw {
        match item.as_str().unwrap_or("") {
            "tools" | "tool_choice" => add("tools"),
            "structured_outputs" | "response_format" | "strict_tool_schemas" => {
                add("structured_outputs")
            }
            "reasoning" | "include_reasoning" | "reasoning_effort" => add("reasoning"),
            "temperature" => add("temperature"),
            "top_p" | "top_k" => add("top_p"),
            "seed" => add("seed"),
            "logprobs" | "top_logprobs" => add("logprobs"),
            _ => {}
        }
    }
    let modalities = openrouter_modalities(entry);
    if modalities.iter().any(|value| value == "image") {
        add("vision");
    }
    if modalities.iter().any(|value| value == "audio") {
        add("audio");
    }
    out
}

fn openrouter_modalities(entry: &Json) -> Vec<String> {
    let mut out = Vec::new();
    let architecture = entry.get("architecture");
    for key in ["input_modalities", "output_modalities"] {
        if let Some(items) = architecture
            .and_then(|value| value.get(key))
            .and_then(Json::as_array)
        {
            for item in items {
                if let Some(value) = item.as_str()
                    && matches!(value, "text" | "image" | "audio" | "video")
                    && !out.iter().any(|seen| seen == value)
                {
                    out.push(value.to_string());
                }
            }
        }
    }
    if out.is_empty() {
        out.push("text".to_string());
    }
    out
}

fn endpoint_caching(endpoints: Option<&[Json]>, cache_read_priced: bool) -> Caching {
    let supported = endpoints.is_some_and(|items| {
        items.iter().any(|endpoint| {
            endpoint
                .get("supports_implicit_caching")
                .and_then(Json::as_bool)
                .unwrap_or(false)
        })
    });
    Caching {
        supported,
        modes: if supported {
            vec!["implicit".to_string()]
        } else {
            Vec::new()
        },
        min_tokens: None,
        cache_read_priced,
    }
}

fn openrouter_endpoints(
    provider: &ProviderInfo,
    secret: Option<&str>,
    model_id: &str,
    transport: &dyn HttpTransport,
) -> Result<Vec<Json>, String> {
    let url = join_url(&provider.api_base, &format!("models/{model_id}/endpoints"));
    let payload = get_json(transport, provider, secret, &url)?;
    payload
        .get("data")
        .and_then(|data| data.get("endpoints"))
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .ok_or_else(|| format!("model {model_id} endpoints response has no data.endpoints"))
}

pub fn fetch_openrouter_endpoint_rates(
    provider: &ProviderInfo,
    model_id: &str,
    transport: &dyn HttpTransport,
    credentials: &dyn CredentialStore,
) -> Result<Vec<EndpointRate>, String> {
    let secret = resolve_secret(provider, credentials)?;
    fetch_openrouter_endpoint_rates_with_secret(provider, model_id, secret.as_deref(), transport)
}

pub fn fetch_openrouter_endpoint_rates_with_secret(
    provider: &ProviderInfo,
    model_id: &str,
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<Vec<EndpointRate>, String> {
    let base = crate::provider::pricing::base_model_id(model_id);
    let endpoints = openrouter_endpoints(provider, secret, base, transport)?;
    endpoints
        .iter()
        .map(parse_endpoint_rate)
        .collect::<Result<Vec<_>, _>>()
}

fn parse_endpoint_rate(value: &Json) -> Result<EndpointRate, String> {
    let provider_name = value
        .get("provider_name")
        .and_then(Json::as_str)
        .ok_or_else(|| "endpoint has no provider_name".to_string())?;
    let pricing = value
        .get("pricing")
        .ok_or_else(|| "endpoint has no pricing".to_string())?;
    Ok(EndpointRate {
        provider_name: provider_name.to_string(),
        service_tier: value
            .get("service_tier")
            .and_then(Json::as_str)
            .map(str::to_string),
        prompt_per_token: number(pricing, "prompt")
            .ok_or_else(|| format!("endpoint {provider_name} has no prompt price"))?,
        completion_per_token: number(pricing, "completion")
            .ok_or_else(|| format!("endpoint {provider_name} has no completion price"))?,
        cache_read_per_token: number(pricing, "input_cache_read"),
    })
}
