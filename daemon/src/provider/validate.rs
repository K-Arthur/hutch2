use std::collections::HashMap;

use super::types::*;
pub fn validate_provider_record(record: &ProviderRecord) -> Result<(), String> {
    super::validate_v14::validate_contract_version(&record.contract_version)?;
    validate_provider(&record.provider)?;
    if record.fetched_at.is_empty() {
        return Err("provider record fetched_at must not be empty".to_string());
    }
    if record.models.is_empty() {
        return Err("provider record has no models".to_string());
    }
    let mut model_ids = HashMap::new();
    for model in &record.models {
        if model_ids.insert(model.id.clone(), ()).is_some() {
            return Err(format!("duplicate model id {}", model.id));
        }
        validate_model(&record.provider.kind, model)?;
    }
    validate_routing(&record.routing)?;
    validate_fallbacks(record)?;
    validate_variants(record)?;
    validate_zdr(record)?;
    validate_bot_keys(record)
}

fn validate_provider(provider: &ProviderInfo) -> Result<(), String> {
    if provider.id.is_empty() {
        return Err("provider id must not be empty".to_string());
    }
    if !(provider.api_base.starts_with("https://") || provider.api_base.starts_with("http://")) {
        return Err("provider api_base must be an http or https URL".to_string());
    }
    if !(provider.auth.credential_ref.starts_with("keychain:")
        || provider.auth.credential_ref.starts_with("env:"))
    {
        return Err("provider credential_ref must be keychain:... or env:...".to_string());
    }
    if provider.auth.method == AuthMethod::None
        && provider.kind.is_hosted()
        && provider.kind != ProviderKind::Other
    {
        return Err("a hosted provider needs an api_key or oauth credential".to_string());
    }
    Ok(())
}

fn validate_model(kind: &ProviderKind, model: &ModelMetadata) -> Result<(), String> {
    if model.context_length == 0 || model.max_output_tokens == 0 {
        return Err(format!(
            "model {} needs a positive context and output size",
            model.id
        ));
    }
    super::validate_v14::validate_model_limits(model)?;
    match model.metadata_source.as_str() {
        "live" => {
            if model.fetched_at.as_deref().unwrap_or("").is_empty() {
                return Err(format!("model {} is live but has no fetched_at", model.id));
            }
        }
        "pinned" => {
            if kind.is_hosted() {
                return Err(format!(
                    "hosted model {} may not use pinned metadata",
                    model.id
                ));
            }
        }
        other => {
            return Err(format!(
                "model {} has unknown metadata_source {other}",
                model.id
            ));
        }
    }
    validate_pricing(kind, model)?;
    unique(&model.supported_parameters, "supported_parameters")?;
    unique(&model.modalities, "modalities")?;
    unique(&model.tool_formats, "tool_formats")?;
    if model
        .supported_parameters
        .iter()
        .any(|value| value == "tools")
        && (model.tool_formats.is_empty()
            || model.tool_formats.iter().all(|format| format == "none"))
    {
        return Err(format!(
            "model {} declares tools but no tool format",
            model.id
        ));
    }
    if model.caching.supported && model.caching.modes.is_empty() {
        return Err(format!("model {} declares caching with no mode", model.id));
    }
    super::capability::validate_model_capability(kind, model)?;
    Ok(())
}

fn validate_pricing(kind: &ProviderKind, model: &ModelMetadata) -> Result<(), String> {
    let pricing = &model.pricing;
    if pricing.currency != "USD" {
        return Err(format!("model {} pricing currency must be USD", model.id));
    }
    if !pricing.prompt_per_token.is_finite()
        || !pricing.completion_per_token.is_finite()
        || pricing.prompt_per_token < 0.0
        || pricing.completion_per_token < 0.0
    {
        return Err(format!(
            "model {} pricing must be finite and non-negative",
            model.id
        ));
    }
    if let Some(cache) = pricing.cache_read_per_token
        && (!cache.is_finite() || cache < 0.0)
    {
        return Err(format!(
            "model {} cache pricing must be non-negative",
            model.id
        ));
    }
    super::validate_v14::validate_cache_write_price(model)?;
    if kind.is_hosted() {
        if pricing.source == "pinned" {
            return Err(format!(
                "hosted model {} may not use a pinned price",
                model.id
            ));
        }
    } else {
        if model.tier != Tier::Local {
            return Err(format!("local model {} must use the local tier", model.id));
        }
        if pricing.source != "pinned" {
            return Err(format!(
                "local model {} must state pricing.source pinned",
                model.id
            ));
        }
        if pricing.prompt_per_token != 0.0
            || pricing.completion_per_token != 0.0
            || pricing
                .cache_read_per_token
                .is_some_and(|value| value != 0.0)
        {
            return Err(format!("local model {} must be priced at zero", model.id));
        }
    }
    Ok(())
}

fn unique(values: &[String], name: &str) -> Result<(), String> {
    let mut seen = HashMap::new();
    for value in values {
        if seen.insert(value.clone(), ()).is_some() {
            return Err(format!("{name} contains duplicate {value}"));
        }
    }
    Ok(())
}

fn validate_routing(routing: &RoutingConfig) -> Result<(), String> {
    if routing.data_collection != "deny" {
        return Err("routing.data_collection must be deny".to_string());
    }
    if !routing.require_parameters {
        return Err("routing.require_parameters must be true".to_string());
    }
    if !matches!(routing.sort.as_str(), "price" | "throughput" | "latency") {
        return Err("routing.sort must be price, throughput or latency".to_string());
    }
    for (name, value) in [
        ("prompt", routing.max_price.prompt),
        ("completion", routing.max_price.completion),
        ("request", routing.max_price.request),
    ] {
        if let Some(value) = value
            && (!value.is_finite() || value < 0.0)
        {
            return Err(format!("routing.max_price.{name} must be non-negative"));
        }
    }
    Ok(())
}

fn validate_fallbacks(record: &ProviderRecord) -> Result<(), String> {
    let mut bots = HashMap::new();
    for fallback in &record.fallbacks {
        if bots.insert(fallback.bot_id.clone(), ()).is_some() {
            return Err(format!("duplicate fallback for bot {}", fallback.bot_id));
        }
        if fallback.models.is_empty() {
            return Err(format!(
                "fallback for bot {} has no models",
                fallback.bot_id
            ));
        }
        if fallback.triggers.is_empty() {
            return Err(format!(
                "fallback for bot {} has no triggers",
                fallback.bot_id
            ));
        }
        for trigger in &fallback.triggers {
            if !matches!(trigger.as_str(), "outage" | "rate_limit" | "context_error") {
                return Err(format!(
                    "fallback for bot {} names unknown trigger {trigger}",
                    fallback.bot_id
                ));
            }
        }
        if !fallback.visible_in_transcript {
            return Err("fallbacks must be visible_in_transcript true".to_string());
        }
        for model in &fallback.models {
            if record.model(model).is_none() {
                return Err(format!(
                    "fallback for bot {} names undeclared model {model}",
                    fallback.bot_id
                ));
            }
        }
    }
    Ok(())
}

fn validate_variants(record: &ProviderRecord) -> Result<(), String> {
    for (name, shorthand, variant) in [
        ("floor", ":floor", &record.variants.floor),
        ("nitro", ":nitro", &record.variants.nitro),
        ("exacto", ":exacto", &record.variants.exacto),
        ("free", ":free", &record.variants.free),
    ] {
        if variant.shorthand != shorthand {
            return Err(format!("variants.{name}.shorthand must be {shorthand}"));
        }
        if variant.enabled && record.provider.kind != ProviderKind::OpenRouter {
            return Err(format!(
                "provider {} cannot enable {shorthand}",
                record.provider.id
            ));
        }
    }
    Ok(())
}

fn validate_zdr(record: &ProviderRecord) -> Result<(), String> {
    let zdr = &record.zdr;
    if zdr.scope != "inference_routing_only" {
        return Err("zdr.scope must be inference_routing_only".to_string());
    }
    if zdr.excludes != ["plugins", "web_search"] {
        return Err("zdr.excludes must be plugins and web_search".to_string());
    }
    let note = zdr.note.to_ascii_lowercase();
    if !note.contains("inference routing only")
        || !note.contains("plugins")
        || !note.contains("web search")
    {
        return Err(
            "zdr.note must state the limit: inference routing only, never plugins or web search"
                .to_string(),
        );
    }
    if zdr.enabled {
        if record.provider.kind != ProviderKind::OpenRouter {
            return Err(format!("provider {} cannot honour ZDR", record.provider.id));
        }
        if zdr.provider_flag.as_deref().unwrap_or("").is_empty() {
            return Err("zdr.provider_flag is required when ZDR is enabled".to_string());
        }
    }
    Ok(())
}

fn validate_bot_keys(record: &ProviderRecord) -> Result<(), String> {
    let mut bots = HashMap::new();
    let mut refs = HashMap::new();
    for key in &record.bot_keys {
        if bots.insert(key.bot_id.clone(), ()).is_some() {
            return Err(format!("duplicate bot key for {}", key.bot_id));
        }
        if refs.insert(key.key_ref.clone(), ()).is_some() {
            return Err(format!("duplicate bot key ref {}", key.key_ref));
        }
        if !(key.key_ref.starts_with("keychain:") || key.key_ref.starts_with("env:")) {
            return Err("bot key_ref must be keychain:... or env:...".to_string());
        }
        if key.provider_spend_limit_usd < 0.0 || !key.provider_spend_limit_usd.is_finite() {
            return Err("bot provider_spend_limit_usd must be non-negative".to_string());
        }
        if key.limit_enforced_by != "provider" {
            return Err("bot key limit_enforced_by must be provider".to_string());
        }
        if let Some(cap) = key.hutch_cap_usd
            && (cap < 0.0 || !cap.is_finite())
        {
            return Err("bot key hutch_cap_usd must be non-negative".to_string());
        }
    }
    Ok(())
}
#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
