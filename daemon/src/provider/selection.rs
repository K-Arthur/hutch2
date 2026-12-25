use super::routing::{CapabilityNeeds, RunRequest};
use super::store_config::LoadedConfig;
use super::types::*;

pub(super) fn provider_order(config: &LoadedConfig) -> Vec<String> {
    let mut order = Vec::new();
    for provider in &config.router.provider_order {
        if config.providers.contains_key(provider) && !order.contains(provider) {
            order.push(provider.clone());
        }
    }
    for provider in config.providers.keys() {
        if !order.contains(provider) {
            order.push(provider.clone());
        }
    }
    order
}

pub(super) fn select_candidate(
    config: &LoadedConfig,
    order: &[String],
    rule: &DifficultyRule,
    choice: &BotChoice,
    request: &RunRequest,
) -> Result<(ProviderRecord, ModelMetadata, bool, String), String> {
    if choice.sticky {
        return select_sticky(config, order, rule, choice, request);
    }
    let (provider, model) = select_from(
        config,
        order,
        rule,
        rule.provider.as_deref(),
        rule.model.as_deref(),
        true,
        request,
    )?;
    let reason = format!(
        "rule {} sent {} difficulty to the {} tier: {}",
        rule.id,
        request.difficulty.as_str(),
        rule.tier.as_str(),
        rule.reason
    );
    Ok((provider, model, false, reason))
}

fn select_sticky(
    config: &LoadedConfig,
    order: &[String],
    rule: &DifficultyRule,
    choice: &BotChoice,
    request: &RunRequest,
) -> Result<(ProviderRecord, ModelMetadata, bool, String), String> {
    let provider_filter = choice.provider.as_deref();
    let model_filter = choice.model.as_deref();
    let use_tier = model_filter.is_none();
    let (provider, model) = select_from(
        config,
        order,
        rule,
        provider_filter,
        model_filter,
        use_tier,
        request,
    )?;
    let reason = match (&choice.provider, &choice.model) {
        (Some(provider_id), Some(model_id)) => format!(
            "bot {} is pinned to provider {provider_id} and model {model_id}; rule {} did not override the pin",
            request.bot_id, rule.id
        ),
        (Some(provider_id), None) => format!(
            "bot {} is pinned to provider {provider_id}; rule {} selected a {} model inside the pin",
            request.bot_id,
            rule.id,
            rule.tier.as_str()
        ),
        (None, Some(model_id)) => format!(
            "bot {} is pinned to model {model_id}; rule {} did not override the pin",
            request.bot_id, rule.id
        ),
        (None, None) => unreachable!("sticky bots are validated to have a pin"),
    };
    Ok((provider, model, true, reason))
}

fn select_from(
    config: &LoadedConfig,
    order: &[String],
    rule: &DifficultyRule,
    provider_filter: Option<&str>,
    model_filter: Option<&str>,
    use_tier: bool,
    request: &RunRequest,
) -> Result<(ProviderRecord, ModelMetadata), String> {
    let needs = request.effective_needs();
    let mut vision_error = None;
    for provider_id in order {
        if provider_filter.is_some_and(|wanted| wanted != provider_id) {
            continue;
        }
        let record = &config.providers[provider_id];
        for model in &record.models {
            let model_matches = model_filter
                .is_none_or(|wanted| super::registry::model_id_matches(&model.id, wanted));
            if !model_matches {
                continue;
            }
            if use_tier && model_filter.is_none() && model.tier != rule.tier {
                continue;
            }
            match supports_needs(record, model, &needs) {
                Ok(()) => return Ok((record.clone(), model.clone())),
                Err(error) if error.starts_with("vision_not_supported") => {
                    vision_error = Some(error);
                }
                Err(_) => {}
            }
        }
    }
    if let Some(error) = vision_error {
        return Err(error);
    }
    Err(format!(
        "no declared model satisfies provider pin {:?}, model pin {:?}, tier {}, and {} for bot {}",
        provider_filter,
        model_filter,
        rule.tier.as_str(),
        capability_note(&needs),
        request.bot_id
    ))
}

pub fn supports_needs(
    provider: &ProviderRecord,
    model: &ModelMetadata,
    needs: &CapabilityNeeds,
) -> Result<(), String> {
    let capabilities = super::registry::model_capabilities(&provider.provider, model);
    if needs.tools {
        if !model
            .supported_parameters
            .iter()
            .any(|value| value == "tools")
        {
            return Err(format!("model {} does not declare tools", model.id));
        }
        if !tool_format_compatible(&provider.provider.kind, &model.tool_formats) {
            return Err(format!("model {} has no compatible tool format", model.id));
        }
    }
    if needs.structured_outputs
        && !model
            .supported_parameters
            .iter()
            .any(|value| value == "structured_outputs")
    {
        return Err(format!(
            "model {} does not declare structured outputs",
            model.id
        ));
    }
    if needs.streaming
        && !model
            .supported_parameters
            .iter()
            .any(|value| value == "streaming")
    {
        return Err(format!("model {} does not declare streaming", model.id));
    }
    if let Some(minimum) = needs.min_context
        && model.context_length < minimum
    {
        return Err(format!(
            "model {} context {} is below the required {minimum}",
            model.id, model.context_length
        ));
    }
    check_modality_needs(&capabilities, model, needs)?;
    if needs.persistent {
        persistent_compatible(provider, model)?;
    }
    Ok(())
}

fn check_modality_needs(
    capabilities: &super::registry::ModelCapabilities,
    model: &ModelMetadata,
    needs: &CapabilityNeeds,
) -> Result<(), String> {
    if needs.tool_images && !capabilities.supports_tool_image_results {
        return Err(format!(
            "vision_not_supported: model {} cannot receive image tool results",
            model.id
        ));
    }
    let Some(modality) = &needs.modality else {
        return Ok(());
    };
    if modality == "image" {
        if !capabilities.supports_vision {
            return Err(format!(
                "vision_not_supported: model {} does not declare image/vision input",
                model.id
            ));
        }
    } else if !model.modalities.iter().any(|value| value == modality) {
        return Err(format!("model {} does not declare {modality}", model.id));
    }
    Ok(())
}

fn persistent_compatible(provider: &ProviderRecord, model: &ModelMetadata) -> Result<(), String> {
    if !provider.provider.kind.supports_responses_api() {
        return Err(format!(
            "provider {} ({}) does not offer a Responses API route for Persistent mode",
            provider.provider.id,
            provider.provider.kind.as_str()
        ));
    }
    model.persistent_reason().map_err(|reason| {
        format!(
            "model {} does not support Persistent mode: {reason}",
            model.id
        )
    })
}

fn tool_format_compatible(kind: &ProviderKind, formats: &[String]) -> bool {
    let wanted = match kind {
        ProviderKind::Anthropic => "anthropic_tools",
        ProviderKind::OpenRouter => "openrouter_tools",
        ProviderKind::OpenAi
        | ProviderKind::Ollama
        | ProviderKind::LmStudio
        | ProviderKind::Local
        | ProviderKind::Other => "openai_functions",
    };
    formats.iter().any(|format| format == wanted)
}

pub fn capability_note(needs: &CapabilityNeeds) -> String {
    let mut parts = Vec::new();
    if needs.tools {
        parts.push("tools".to_string());
    }
    if needs.structured_outputs {
        parts.push("structured outputs".to_string());
    }
    if let Some(context) = needs.min_context {
        parts.push(format!("at least {context} context tokens"));
    }
    if let Some(modality) = &needs.modality {
        if modality == "image" {
            parts.push("vision".to_string());
        } else {
            parts.push(modality.clone());
        }
    }
    if needs.tool_images {
        parts.push("tool image results".to_string());
    }
    if needs.streaming {
        parts.push("streaming".to_string());
    }
    if needs.persistent {
        parts.push("persistent mode".to_string());
    }
    if parts.is_empty() {
        "text chat with no extra capability".to_string()
    } else {
        parts.join(", ")
    }
}

type FallbackPlan = (Vec<String>, Vec<String>, Vec<String>);

pub(super) fn fallback_chain(
    provider: &ProviderRecord,
    model: &ModelMetadata,
    request: &RunRequest,
) -> Result<FallbackPlan, String> {
    let Some(fallback) = provider
        .fallbacks
        .iter()
        .find(|fallback| fallback.bot_id == request.bot_id)
    else {
        return Ok((vec![model.id.clone()], Vec::new(), Vec::new()));
    };
    let needs = request.effective_needs();
    let mut chain = vec![model.id.clone()];
    let mut skipped = Vec::new();
    for candidate in &fallback.models {
        if super::registry::model_id_matches(&model.id, candidate) || chain.contains(candidate) {
            continue;
        }
        let Some(metadata) = super::registry::find_model(&provider.models, candidate) else {
            skipped.push(candidate.clone());
            continue;
        };
        if supports_needs(provider, metadata, &needs).is_err() {
            skipped.push(candidate.clone());
            continue;
        }
        chain.push(metadata.id.clone());
    }
    Ok((chain, fallback.triggers.clone(), skipped))
}
