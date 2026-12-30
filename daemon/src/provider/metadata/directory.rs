//! Live metadata for the providers in `provider::directory`. The provider's own
//! models list proves the key works and the model is served; the price and
//! limits come from that list where it carries them, otherwise from the public
//! rate sheet. A model with no live price is refused, never guessed.

use crate::json::Json;
use crate::provider::directory::{HostedEntry, PriceSource};

use super::directory_shapes::{chat_capable, find_served, served};
use crate::provider::http::HttpTransport;
use crate::provider::types::*;

use super::hosted::{hosted_caching, rich_tool_formats};
use super::rate_sheet::{self, Card};
use super::{ModelSpec, now};

pub(super) fn models(
    provider: &ProviderInfo,
    entry: &HostedEntry,
    specs: &[ModelSpec],
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<Vec<ModelMetadata>, String> {
    let served = served(provider, entry, secret, transport)?;
    let sheet = match entry.prices {
        PriceSource::RateSheet(_) => Some(rate_sheet::fetch(transport)?),
        _ => None,
    };
    let fetched_at = now();
    specs
        .iter()
        .map(|spec| {
            let listed = find_served(&served, &spec.id).ok_or_else(|| {
                format!("model {} is absent from the provider models API", spec.id)
            })?;
            chat_capable(&spec.id, listed)?;
            let (card, source) = priced(entry, sheet.as_ref(), &spec.id, listed)?;
            metadata(provider, spec, listed, &card, source, &fetched_at)
        })
        .collect()
}

/// The model Hutch suggests when the person names none: the provider's own
/// suggestion when the directory has one, otherwise the newest model the key
/// can use that has a live price, calls tools and answers in text.
pub fn default_model(
    provider: &ProviderInfo,
    entry: &HostedEntry,
    secret: &str,
    transport: &dyn HttpTransport,
) -> Result<String, String> {
    if let Some(model) = entry.default_model {
        return Ok(model.to_string());
    }
    let served = served(provider, entry, Some(secret), transport)?;
    let sheet = match entry.prices {
        PriceSource::RateSheet(_) => Some(rate_sheet::fetch(transport)?),
        _ => None,
    };
    let mut best: Option<(String, String)> = None;
    for listed in &served {
        let Some(id) = listed.get("id").and_then(Json::as_str) else {
            continue;
        };
        let id = id.strip_prefix("models/").unwrap_or(id);
        if chat_capable(id, listed).is_err() {
            continue;
        }
        let Ok((card, _)) = priced(entry, sheet.as_ref(), id, listed) else {
            continue;
        };
        if !card.tools || !card.text_out {
            continue;
        }
        let candidate = (card.release_date.clone(), id.to_string());
        if best.as_ref().is_none_or(|current| candidate > *current) {
            best = Some(candidate);
        }
    }
    best.map(|(_, id)| id).ok_or_else(|| {
        format!(
            "{} lists no model with a live price that calls tools; name a model to connect",
            entry.display_name
        )
    })
}

fn priced(
    entry: &HostedEntry,
    sheet: Option<&Json>,
    model: &str,
    listed: &Json,
) -> Result<(Card, &'static str), String> {
    match (entry.prices, sheet) {
        (PriceSource::RateSheet(catalogs), Some(sheet)) => {
            let priced = rate_sheet::lookup(sheet, catalogs, model).ok_or_else(|| {
                format!(
                    "model {model} has no live price in the rate sheet; Hutch will not guess one"
                )
            })?;
            Ok((rate_sheet::card(model, priced)?, "provider_rate_sheet"))
        }
        (PriceSource::ModelsApi, _) => {
            Ok((rate_sheet::card(model, listed)?, "provider_models_api"))
        }
        _ => Err(format!("model {model} has no live price source")),
    }
}

fn supported_parameters(card: &Card) -> Vec<String> {
    let mut parameters = if card.tools {
        vec!["tools".to_string()]
    } else {
        Vec::new()
    };
    if card.modalities.iter().any(|value| value == "image") {
        parameters.push("vision".to_string());
    }
    if card.reasoning {
        parameters.push("reasoning".to_string());
    }
    parameters
}

fn metadata(
    provider: &ProviderInfo,
    spec: &ModelSpec,
    listed: &Json,
    card: &Card,
    source: &str,
    fetched_at: &str,
) -> Result<ModelMetadata, String> {
    let size = |value: u64, label: &str| {
        u32::try_from(value).map_err(|_| format!("model {} {label} is too large", spec.id))
    };
    let supported_parameters = supported_parameters(card);
    let tool_formats = rich_tool_formats(provider, &supported_parameters);
    let responses_api =
        crate::provider::capability::live_capability(listed, provider.kind, card.tools, fetched_at);
    let execution_modes =
        crate::provider::capability::verified_execution_modes(responses_api.as_ref());
    Ok(ModelMetadata {
        id: spec.id.clone(),
        display_name: listed
            .get("display_name")
            .or_else(|| listed.get("name"))
            .and_then(Json::as_str)
            .unwrap_or(&spec.id)
            .to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some(fetched_at.to_string()),
        context_length: size(card.context, "context length")?,
        max_output_tokens: size(card.output, "max output")?,
        hard_limit_tokens: None,
        compaction_trigger_tokens: None,
        output_cap_tokens: None,
        tier: spec.tier,
        pricing: Pricing {
            currency: "USD".to_string(),
            source: source.to_string(),
            fetched_at: fetched_at.to_string(),
            prompt_per_token: card.prompt_per_token,
            completion_per_token: card.completion_per_token,
            cache_read_per_token: card.cache_read_per_token,
            cache_write_per_token: None,
            endpoint: None,
            model_level: true,
        },
        supported_parameters,
        modalities: card.modalities.clone(),
        caching: hosted_caching(provider.kind, card.cache_read_per_token.is_some()),
        tool_formats,
        execution_modes,
        responses_api,
        ..Default::default()
    })
}

#[cfg(test)]
#[path = "directory_tests.rs"]
mod tests;
