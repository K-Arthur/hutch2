use crate::json::Json;
use crate::provider::http::HttpTransport;
use crate::provider::types::*;

use super::{ModelSpec, get_json, join_url, now, number};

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
        .or_else(|| payload.as_array())
        .ok_or_else(|| "models response has no data array".to_string())?;
    let fetched_at = now();
    specs
        .iter()
        .map(|spec| {
            let entry = entries
                .iter()
                .find(|entry| entry.get("id").and_then(Json::as_str) == Some(spec.id.as_str()))
                .ok_or_else(|| {
                    format!("model {} is absent from the provider models API", spec.id)
                })?;
            rich_model(provider, spec, entry, &fetched_at)
        })
        .collect()
}

fn rich_model(
    provider: &ProviderInfo,
    spec: &ModelSpec,
    entry: &Json,
    fetched_at: &str,
) -> Result<ModelMetadata, String> {
    let context_length = live_u64(
        entry,
        &["context_length", "context_window", "max_context_length"],
        spec,
        "context length",
    )?;
    let max_output_tokens = live_u64(
        entry,
        &["max_output_tokens", "max_completion_tokens"],
        spec,
        "max output tokens",
    )?;
    let pricing = rich_pricing(spec, entry, fetched_at)?;
    let cache_read_priced = pricing.cache_read_per_token.is_some();
    let mut supported_parameters = rich_parameters(entry);
    let modalities = rich_modalities(entry);
    if modalities.iter().any(|value| value == "image")
        && !supported_parameters.iter().any(|value| value == "vision")
    {
        supported_parameters.push("vision".to_string());
    }
    let tool_formats = rich_tool_formats(provider, &supported_parameters);
    let tools = supported_parameters.iter().any(|value| value == "tools");
    let responses_api =
        crate::provider::capability::live_capability(entry, provider.kind, tools, fetched_at);
    let execution_modes =
        crate::provider::capability::verified_execution_modes(responses_api.as_ref());
    Ok(ModelMetadata {
        id: spec.id.clone(),
        display_name: entry
            .get("display_name")
            .and_then(Json::as_str)
            .or_else(|| entry.get("name").and_then(Json::as_str))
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
        pricing,
        supported_parameters,
        modalities,
        caching: hosted_caching(provider.kind, cache_read_priced),
        tool_formats,
        execution_modes,
        responses_api,
    })
}

pub(super) fn hosted_caching(kind: ProviderKind, cache_read_priced: bool) -> Caching {
    match kind {
        ProviderKind::Anthropic => Caching {
            supported: true,
            modes: vec!["explicit".to_string()],
            min_tokens: None,
            cache_read_priced,
        },
        ProviderKind::OpenAi => Caching {
            supported: true,
            modes: vec!["implicit".to_string()],
            min_tokens: None,
            cache_read_priced,
        },
        _ => Caching {
            supported: false,
            modes: Vec::new(),
            min_tokens: None,
            cache_read_priced,
        },
    }
}

fn live_u64(entry: &Json, keys: &[&str], spec: &ModelSpec, label: &str) -> Result<u64, String> {
    keys.iter()
        .find_map(|key| entry.get(key).and_then(Json::as_u64))
        .ok_or_else(|| {
            format!(
                "model {} has no live {label}; refusing hand-set metadata",
                spec.id
            )
        })
}

fn rich_pricing(spec: &ModelSpec, entry: &Json, fetched_at: &str) -> Result<Pricing, String> {
    let pricing = entry.get("pricing").ok_or_else(|| {
        format!(
            "model {} has no live pricing; refusing hand-set values",
            spec.id
        )
    })?;
    let prompt = number(pricing, "prompt")
        .or_else(|| number(pricing, "prompt_per_token"))
        .ok_or_else(|| format!("model {} has no live prompt price", spec.id))?;
    let completion = number(pricing, "completion")
        .or_else(|| number(pricing, "completion_per_token"))
        .ok_or_else(|| format!("model {} has no live completion price", spec.id))?;
    let cache_read =
        number(pricing, "input_cache_read").or_else(|| number(pricing, "cache_read_per_token"));
    Ok(Pricing {
        currency: "USD".to_string(),
        source: "provider_models_api".to_string(),
        fetched_at: fetched_at.to_string(),
        prompt_per_token: prompt,
        completion_per_token: completion,
        cache_read_per_token: cache_read,
        cache_write_per_token: None,
        endpoint: None,
        model_level: true,
    })
}

fn rich_parameters(entry: &Json) -> Vec<String> {
    entry
        .get("supported_parameters")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .filter(|value| is_supported_parameter(value))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn rich_modalities(entry: &Json) -> Vec<String> {
    entry
        .get("modalities")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .filter(|value| matches!(*value, "text" | "image" | "audio" | "video"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| vec!["text".to_string()])
}

pub(super) fn rich_tool_formats(provider: &ProviderInfo, parameters: &[String]) -> Vec<String> {
    if !parameters.iter().any(|value| value == "tools") {
        return vec!["none".to_string()];
    }
    vec![match provider.kind {
        ProviderKind::Anthropic => "anthropic_tools".to_string(),
        _ => "openai_functions".to_string(),
    }]
}

fn is_supported_parameter(value: &str) -> bool {
    matches!(
        value,
        "tools"
            | "structured_outputs"
            | "reasoning"
            | "temperature"
            | "top_p"
            | "seed"
            | "logprobs"
            | "vision"
            | "audio"
            | "streaming"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_caching_declares_the_provider_mechanism() {
        let anthropic = hosted_caching(ProviderKind::Anthropic, true);
        assert!(anthropic.supported);
        assert_eq!(anthropic.modes, vec!["explicit"]);
        assert!(anthropic.cache_read_priced);
        let openai = hosted_caching(ProviderKind::OpenAi, false);
        assert!(openai.supported);
        assert_eq!(openai.modes, vec!["implicit"]);
        assert!(!openai.cache_read_priced);
        assert!(!hosted_caching(ProviderKind::Other, true).supported);
    }
}
