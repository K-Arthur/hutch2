use crate::json::Json;

use super::types::*;

pub fn provider_record_to_json(record: &ProviderRecord) -> Json {
    Json::object(vec![
        ("contract_version", Json::string(&record.contract_version)),
        ("provider", provider_info_json(&record.provider)),
        ("fetched_at", Json::string(&record.fetched_at)),
        (
            "models",
            Json::Array(record.models.iter().map(model_json).collect()),
        ),
        ("routing", routing_json(&record.routing)),
        (
            "fallbacks",
            Json::Array(record.fallbacks.iter().map(fallback_json).collect()),
        ),
        ("variants", variants_json(&record.variants)),
        ("zdr", zdr_json(&record.zdr)),
        (
            "bot_keys",
            Json::Array(record.bot_keys.iter().map(bot_key_json).collect()),
        ),
    ])
}

pub fn provider_info_json(provider: &ProviderInfo) -> Json {
    let mut entries = vec![
        ("id".to_string(), Json::string(&provider.id)),
        ("kind".to_string(), Json::string(provider.kind.as_str())),
        (
            "display_name".to_string(),
            Json::string(&provider.display_name),
        ),
        ("api_base".to_string(), Json::string(&provider.api_base)),
        (
            "auth".to_string(),
            Json::object(vec![
                ("method", Json::string(provider.auth.method.as_str())),
                (
                    "credential_ref",
                    Json::string(&provider.auth.credential_ref),
                ),
            ]),
        ),
    ];
    if let Some(protocol) = &provider.protocol {
        entries.push(("protocol".to_string(), Json::string(protocol)));
    }
    if let Some(region) = &provider.region {
        entries.push(("region".to_string(), Json::string(region)));
    }
    if !provider.runtimes.is_empty() {
        entries.push((
            "runtimes".to_string(),
            Json::Array(provider.runtimes.iter().map(Json::string).collect()),
        ));
    }
    if let Some(organization) = &provider.organization {
        entries.push(("organization".to_string(), Json::string(organization)));
    }
    if let Some(project) = &provider.project {
        entries.push(("project".to_string(), Json::string(project)));
    }
    if let Some(version) = &provider.api_version {
        entries.push(("api_version".to_string(), Json::string(version)));
    }
    if !provider.headers.is_empty() {
        entries.push((
            "headers".to_string(),
            Json::Object(
                provider
                    .headers
                    .iter()
                    .map(|(name, value)| (name.clone(), Json::string(value)))
                    .collect(),
            ),
        ));
    }
    Json::Object(entries)
}

pub fn model_json(model: &ModelMetadata) -> Json {
    let mut entries = base_model_entries(model);
    push_model_parameter_entries(&mut entries, model);
    push_model_extensions(&mut entries, model);
    Json::Object(entries)
}

fn base_model_entries(model: &ModelMetadata) -> Vec<(String, Json)> {
    vec![
        ("id".to_string(), Json::string(&model.id)),
        (
            "display_name".to_string(),
            Json::string(&model.display_name),
        ),
        (
            "metadata_source".to_string(),
            Json::string(&model.metadata_source),
        ),
        (
            "fetched_at".to_string(),
            Json::from(model.fetched_at.clone()),
        ),
        (
            "context_length".to_string(),
            Json::from(model.context_length),
        ),
        (
            "max_output_tokens".to_string(),
            Json::from(model.max_output_tokens),
        ),
        (
            "hard_limit_tokens".to_string(),
            Json::from(model.hard_limit_tokens),
        ),
        (
            "compaction_trigger_tokens".to_string(),
            Json::from(model.compaction_trigger_tokens),
        ),
        (
            "output_cap_tokens".to_string(),
            Json::from(model.output_cap_tokens),
        ),
        ("tier".to_string(), Json::string(model.tier.as_str())),
        ("pricing".to_string(), pricing_json(&model.pricing)),
    ]
}

fn push_model_parameter_entries(entries: &mut Vec<(String, Json)>, model: &ModelMetadata) {
    entries.push((
        "supported_parameters".to_string(),
        Json::Array(
            model
                .supported_parameters
                .iter()
                .map(Json::string)
                .collect(),
        ),
    ));
    entries.push((
        "modalities".to_string(),
        Json::Array(model.modalities.iter().map(Json::string).collect()),
    ));
    entries.push(("caching".to_string(), caching_json(&model.caching)));
    entries.push((
        "tool_formats".to_string(),
        Json::Array(model.tool_formats.iter().map(Json::string).collect()),
    ));
    entries.push((
        "execution_modes".to_string(),
        Json::Array(model.execution_modes.iter().map(Json::string).collect()),
    ));
    entries.push((
        "responses_api".to_string(),
        model
            .responses_api
            .as_ref()
            .map(|api| api.to_json())
            .unwrap_or(Json::Null),
    ));
}

fn push_model_extensions(entries: &mut Vec<(String, Json)>, model: &ModelMetadata) {
    if let Some(canonical) = &model.canonical_id {
        entries.push(("canonical_id".to_string(), Json::string(canonical)));
    }
    if !model.aliases.is_empty() {
        entries.push((
            "aliases".to_string(),
            Json::Array(model.aliases.iter().map(Json::string).collect()),
        ));
    }
    if !model.route_capabilities.is_empty() {
        entries.push((
            "route_capabilities".to_string(),
            Json::Array(
                model
                    .route_capabilities
                    .iter()
                    .map(|route| route.to_json())
                    .collect(),
            ),
        ));
    }
}

fn pricing_json(pricing: &Pricing) -> Json {
    Json::object(vec![
        ("currency", Json::string(&pricing.currency)),
        ("source", Json::string(&pricing.source)),
        ("fetched_at", Json::string(&pricing.fetched_at)),
        ("prompt_per_token", Json::from(pricing.prompt_per_token)),
        (
            "completion_per_token",
            Json::from(pricing.completion_per_token),
        ),
        (
            "cache_read_per_token",
            Json::from(pricing.cache_read_per_token),
        ),
        (
            "cache_write_per_token",
            Json::from(pricing.cache_write_per_token),
        ),
        ("endpoint", Json::from(pricing.endpoint.clone())),
        ("model_level", Json::from(pricing.model_level)),
    ])
}

fn caching_json(caching: &Caching) -> Json {
    Json::object(vec![
        ("supported", Json::from(caching.supported)),
        (
            "modes",
            Json::Array(caching.modes.iter().map(Json::string).collect()),
        ),
        ("min_tokens", Json::from(caching.min_tokens)),
        ("cache_read_priced", Json::from(caching.cache_read_priced)),
    ])
}

pub fn routing_json(routing: &RoutingConfig) -> Json {
    Json::object(vec![
        (
            "order",
            Json::Array(routing.order.iter().map(Json::string).collect()),
        ),
        (
            "only",
            Json::Array(routing.only.iter().map(Json::string).collect()),
        ),
        (
            "ignore",
            Json::Array(routing.ignore.iter().map(Json::string).collect()),
        ),
        ("sort", Json::string(&routing.sort)),
        (
            "max_price",
            Json::object(vec![
                ("prompt", Json::from(routing.max_price.prompt)),
                ("completion", Json::from(routing.max_price.completion)),
                ("request", Json::from(routing.max_price.request)),
            ]),
        ),
        ("data_collection", Json::string(&routing.data_collection)),
        ("require_parameters", Json::from(routing.require_parameters)),
        ("allow_fallbacks", Json::from(routing.allow_fallbacks)),
    ])
}

fn fallback_json(fallback: &Fallback) -> Json {
    Json::object(vec![
        ("bot_id", Json::string(&fallback.bot_id)),
        (
            "models",
            Json::Array(fallback.models.iter().map(Json::string).collect()),
        ),
        (
            "triggers",
            Json::Array(fallback.triggers.iter().map(Json::string).collect()),
        ),
        (
            "visible_in_transcript",
            Json::from(fallback.visible_in_transcript),
        ),
    ])
}

fn variants_json(variants: &Variants) -> Json {
    Json::object(vec![
        ("floor", variant_json(&variants.floor)),
        ("nitro", variant_json(&variants.nitro)),
        ("exacto", variant_json(&variants.exacto)),
        ("free", variant_json(&variants.free)),
    ])
}

fn variant_json(variant: &Variant) -> Json {
    Json::object(vec![
        ("enabled", Json::from(variant.enabled)),
        ("shorthand", Json::string(&variant.shorthand)),
        ("use_for", Json::string(&variant.use_for)),
        (
            "constraints",
            Json::Array(variant.constraints.iter().map(Json::string).collect()),
        ),
    ])
}

fn zdr_json(zdr: &Zdr) -> Json {
    Json::object(vec![
        ("enabled", Json::from(zdr.enabled)),
        ("scope", Json::string(&zdr.scope)),
        (
            "excludes",
            Json::Array(zdr.excludes.iter().map(Json::string).collect()),
        ),
        ("enforcement", Json::string(zdr.enforcement.as_str())),
        ("provider_flag", Json::from(zdr.provider_flag.clone())),
        ("note", Json::string(&zdr.note)),
    ])
}

pub fn bot_key_json(key: &BotKey) -> Json {
    Json::object(vec![
        ("bot_id", Json::string(&key.bot_id)),
        ("key_ref", Json::string(&key.key_ref)),
        (
            "provider_spend_limit_usd",
            Json::from(key.provider_spend_limit_usd),
        ),
        ("limit_enforced_by", Json::string(&key.limit_enforced_by)),
        ("hutch_cap_usd", Json::from(key.hutch_cap_usd)),
    ])
}
