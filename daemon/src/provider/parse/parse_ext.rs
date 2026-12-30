//! Provider record sub-parsers: pricing, caching, routing, fallbacks, variants, ZDR and bot keys.

use crate::json::Json;

use crate::provider::parse_json::*;
use crate::provider::types::*;

pub(super) fn parse_pricing(value: &Json) -> Result<Pricing, String> {
    check_keys(
        value,
        &[
            "currency",
            "source",
            "fetched_at",
            "prompt_per_token",
            "completion_per_token",
            "cache_read_per_token",
            "cache_write_per_token",
            "endpoint",
            "model_level",
        ],
        "pricing",
    )?;
    let cache_write_per_token = optional_f64(value, "cache_write_per_token", "pricing")?;
    if let Some(rate) = cache_write_per_token
        && (!rate.is_finite() || rate < 0.0)
    {
        return Err("pricing: cache_write_per_token must be non-negative".to_string());
    }
    Ok(Pricing {
        currency: required_str(value, "currency", "pricing")?.to_string(),
        source: required_enum(value, "source", "pricing", |text| match text {
            "provider_models_api" | "provider_rate_sheet" | "pinned" => Ok(text.to_string()),
            other => Err(format!("unknown pricing source {other}")),
        })?,
        fetched_at: required_str(value, "fetched_at", "pricing")?.to_string(),
        prompt_per_token: required_f64(value, "prompt_per_token", "pricing")?,
        completion_per_token: required_f64(value, "completion_per_token", "pricing")?,
        cache_read_per_token: optional_f64(value, "cache_read_per_token", "pricing")?,
        cache_write_per_token,
        endpoint: optional_str(value, "endpoint", "pricing")?.map(str::to_string),
        model_level: required_bool(value, "model_level", "pricing")?,
    })
}

pub(super) fn parse_caching(value: &Json) -> Result<Caching, String> {
    check_keys(
        value,
        &["supported", "modes", "min_tokens", "cache_read_priced"],
        "caching",
    )?;
    Ok(Caching {
        supported: required_bool(value, "supported", "caching")?,
        modes: enum_array(value, "modes", "caching", &["implicit", "explicit"])?,
        min_tokens: optional_u32(value, "min_tokens", "caching")?,
        cache_read_priced: required_bool(value, "cache_read_priced", "caching")?,
    })
}

pub(super) fn parse_routing(value: &Json) -> Result<RoutingConfig, String> {
    check_keys(
        value,
        &[
            "order",
            "only",
            "ignore",
            "sort",
            "max_price",
            "data_collection",
            "require_parameters",
            "allow_fallbacks",
        ],
        "routing",
    )?;
    Ok(RoutingConfig {
        order: string_array(value, "order", "routing")?,
        only: string_array(value, "only", "routing")?,
        ignore: string_array(value, "ignore", "routing")?,
        sort: required_enum(value, "sort", "routing", |text| match text {
            "price" | "throughput" | "latency" => Ok(text.to_string()),
            other => Err(format!("unknown sort {other}")),
        })?,
        max_price: parse_max_price(required_object(value, "max_price", "routing")?)?,
        data_collection: required_str(value, "data_collection", "routing")?.to_string(),
        require_parameters: required_bool(value, "require_parameters", "routing")?,
        allow_fallbacks: required_bool(value, "allow_fallbacks", "routing")?,
    })
}

pub(super) fn parse_max_price(value: &Json) -> Result<MaxPrice, String> {
    check_keys(
        value,
        &["prompt", "completion", "request"],
        "routing.max_price",
    )?;
    Ok(MaxPrice {
        prompt: optional_f64(value, "prompt", "routing.max_price")?,
        completion: optional_f64(value, "completion", "routing.max_price")?,
        request: optional_f64(value, "request", "routing.max_price")?,
    })
}

pub(super) fn parse_fallbacks(value: &Json) -> Result<Vec<Fallback>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "fallbacks must be an array".to_string())?;
    items.iter().map(parse_fallback).collect()
}

pub(super) fn parse_fallback(value: &Json) -> Result<Fallback, String> {
    check_keys(
        value,
        &["bot_id", "models", "triggers", "visible_in_transcript"],
        "fallback",
    )?;
    Ok(Fallback {
        bot_id: required_str(value, "bot_id", "fallback")?.to_string(),
        models: string_array(value, "models", "fallback")?,
        triggers: enum_array(
            value,
            "triggers",
            "fallback",
            &["outage", "rate_limit", "context_error"],
        )?,
        visible_in_transcript: required_bool(value, "visible_in_transcript", "fallback")?,
    })
}

pub(super) fn parse_variants(value: &Json) -> Result<Variants, String> {
    check_keys(value, &["floor", "nitro", "exacto", "free"], "variants")?;
    Ok(Variants {
        floor: parse_variant(
            required_object(value, "floor", "variants")?,
            "variants.floor",
        )?,
        nitro: parse_variant(
            required_object(value, "nitro", "variants")?,
            "variants.nitro",
        )?,
        exacto: parse_variant(
            required_object(value, "exacto", "variants")?,
            "variants.exacto",
        )?,
        free: parse_variant(required_object(value, "free", "variants")?, "variants.free")?,
    })
}

pub(super) fn parse_variant(value: &Json, context: &str) -> Result<Variant, String> {
    check_keys(
        value,
        &["enabled", "shorthand", "use_for", "constraints"],
        context,
    )?;
    Ok(Variant {
        enabled: required_bool(value, "enabled", context)?,
        shorthand: required_str(value, "shorthand", context)?.to_string(),
        use_for: required_str(value, "use_for", context)?.to_string(),
        constraints: string_array(value, "constraints", context)?,
    })
}

pub(super) fn parse_zdr(value: &Json) -> Result<Zdr, String> {
    check_keys(
        value,
        &[
            "enabled",
            "scope",
            "excludes",
            "enforcement",
            "provider_flag",
            "note",
        ],
        "zdr",
    )?;
    Ok(Zdr {
        enabled: required_bool(value, "enabled", "zdr")?,
        scope: required_str(value, "scope", "zdr")?.to_string(),
        excludes: string_array(value, "excludes", "zdr")?,
        enforcement: required_enum(value, "enforcement", "zdr", ZdrEnforcement::parse)?,
        provider_flag: optional_str(value, "provider_flag", "zdr")?.map(str::to_string),
        note: required_str(value, "note", "zdr")?.to_string(),
    })
}

pub(super) fn parse_bot_keys(value: &Json) -> Result<Vec<BotKey>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "bot_keys must be an array".to_string())?;
    items.iter().map(parse_bot_key).collect()
}

pub(super) fn parse_bot_key(value: &Json) -> Result<BotKey, String> {
    check_keys(
        value,
        &[
            "bot_id",
            "key_ref",
            "provider_spend_limit_usd",
            "limit_enforced_by",
            "hutch_cap_usd",
        ],
        "bot key",
    )?;
    Ok(BotKey {
        bot_id: required_str(value, "bot_id", "bot key")?.to_string(),
        key_ref: required_str(value, "key_ref", "bot key")?.to_string(),
        provider_spend_limit_usd: required_f64(value, "provider_spend_limit_usd", "bot key")?,
        limit_enforced_by: required_str(value, "limit_enforced_by", "bot key")?.to_string(),
        hutch_cap_usd: optional_f64(value, "hutch_cap_usd", "bot key")?,
    })
}
