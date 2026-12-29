use crate::json::Json;

mod parse_ext;

use super::parse_json::*;
use super::types::*;

const SUPPORTED_PARAMETERS: &[&str] = &[
    "tools",
    "structured_outputs",
    "reasoning",
    "temperature",
    "top_p",
    "seed",
    "logprobs",
    "vision",
    "audio",
    "streaming",
];
const MODALITIES: &[&str] = &["text", "image", "audio", "video"];
const TOOL_FORMATS: &[&str] = &[
    "openai_functions",
    "anthropic_tools",
    "openrouter_tools",
    "mcp",
    "none",
];
const MODEL_KEYS: &[&str] = &[
    "id",
    "display_name",
    "metadata_source",
    "fetched_at",
    "context_length",
    "max_output_tokens",
    "hard_limit_tokens",
    "compaction_trigger_tokens",
    "output_cap_tokens",
    "tier",
    "pricing",
    "supported_parameters",
    "modalities",
    "caching",
    "tool_formats",
    "execution_modes",
    "responses_api",
    "canonical_id",
    "aliases",
    "route_capabilities",
];

pub fn parse_provider_record(value: &Json) -> Result<ProviderRecord, String> {
    check_keys(
        value,
        &[
            "contract_version",
            "provider",
            "fetched_at",
            "models",
            "routing",
            "fallbacks",
            "variants",
            "zdr",
            "bot_keys",
        ],
        "provider record",
    )?;
    let contract_version = required_str(value, "contract_version", "provider record")?.to_string();
    let provider = parse_provider_info(required_object(value, "provider", "provider record")?)?;
    let fetched_at = required_str(value, "fetched_at", "provider record")?.to_string();
    let models = parse_models(required_object(value, "models", "provider record")?)?;
    let routing = parse_ext::parse_routing(required_object(value, "routing", "provider record")?)?;
    let fallbacks =
        parse_ext::parse_fallbacks(required_object(value, "fallbacks", "provider record")?)?;
    let variants =
        parse_ext::parse_variants(required_object(value, "variants", "provider record")?)?;
    let zdr = parse_ext::parse_zdr(required_object(value, "zdr", "provider record")?)?;
    let bot_keys =
        parse_ext::parse_bot_keys(required_object(value, "bot_keys", "provider record")?)?;
    Ok(ProviderRecord {
        contract_version,
        provider,
        fetched_at,
        models,
        routing,
        fallbacks,
        variants,
        zdr,
        bot_keys,
    })
}

fn parse_provider_info(value: &Json) -> Result<ProviderInfo, String> {
    check_keys(
        value,
        &[
            "id",
            "kind",
            "display_name",
            "api_base",
            "auth",
            "protocol",
            "region",
            "runtimes",
            "organization",
            "project",
            "api_version",
            "headers",
        ],
        "provider",
    )?;
    let auth = required_object(value, "auth", "provider")?;
    check_keys(auth, &["method", "credential_ref"], "provider.auth")?;
    let protocol = optional_str(value, "protocol", "provider")?.map(str::to_string);
    if let Some(protocol) = &protocol
        && super::definition::ProviderProtocol::parse(protocol).is_none()
    {
        return Err(format!("provider: unknown protocol {protocol}"));
    }
    let region = optional_str(value, "region", "provider")?.map(str::to_string);
    let runtimes = optional_string_array(value, "runtimes", "provider")?;
    for runtime in &runtimes {
        if super::runtime::RuntimeId::parse(runtime).is_none() {
            return Err(format!("provider: runtimes has unknown value {runtime}"));
        }
    }
    Ok(ProviderInfo {
        id: required_str(value, "id", "provider")?.to_string(),
        kind: required_enum(value, "kind", "provider", ProviderKind::parse)?,
        display_name: required_str(value, "display_name", "provider")?.to_string(),
        api_base: required_str(value, "api_base", "provider")?.to_string(),
        auth: ProviderAuth {
            method: required_enum(auth, "method", "provider.auth", AuthMethod::parse)?,
            credential_ref: required_str(auth, "credential_ref", "provider.auth")?.to_string(),
        },
        protocol,
        region,
        runtimes,
        organization: optional_str(value, "organization", "provider")?.map(str::to_string),
        project: optional_str(value, "project", "provider")?.map(str::to_string),
        api_version: optional_str(value, "api_version", "provider")?.map(str::to_string),
        headers: super::parse_json::parse_headers(value)?,
    })
}

fn parse_models(value: &Json) -> Result<Vec<ModelMetadata>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "models must be an array".to_string())?;
    items.iter().map(parse_model).collect()
}

fn parse_model(value: &Json) -> Result<ModelMetadata, String> {
    check_keys(value, MODEL_KEYS, "model")?;
    let (hard_limit_tokens, compaction_trigger_tokens, output_cap_tokens) =
        parse_optional_limits(value)?;
    let execution_modes = super::capability::parse_execution_modes(value, "model")?;
    let responses_api = super::capability::parse_responses_api(value, "model")?;
    let (canonical_id, aliases) = super::parse_v13::parse_identity(value)?;
    let route_capabilities = super::parse_v13::parse_route_capabilities(value)?;
    Ok(ModelMetadata {
        id: required_str(value, "id", "model")?.to_string(),
        display_name: required_str(value, "display_name", "model")?.to_string(),
        metadata_source: required_str(value, "metadata_source", "model")?.to_string(),
        fetched_at: optional_str(value, "fetched_at", "model")?.map(str::to_string),
        context_length: required_u32(value, "context_length", "model")?,
        max_output_tokens: required_u32(value, "max_output_tokens", "model")?,
        hard_limit_tokens,
        compaction_trigger_tokens,
        output_cap_tokens,
        tier: required_enum(value, "tier", "model", Tier::parse)?,
        pricing: parse_ext::parse_pricing(required_object(value, "pricing", "model")?)?,
        supported_parameters: enum_array(
            value,
            "supported_parameters",
            "model",
            SUPPORTED_PARAMETERS,
        )?,
        modalities: enum_array(value, "modalities", "model", MODALITIES)?,
        caching: parse_ext::parse_caching(required_object(value, "caching", "model")?)?,
        tool_formats: enum_array(value, "tool_formats", "model", TOOL_FORMATS)?,
        execution_modes,
        responses_api,
        canonical_id,
        aliases,
        route_capabilities,
    })
}

type ModelLimits = (Option<u32>, Option<u32>, Option<u32>);

fn parse_optional_limits(value: &Json) -> Result<ModelLimits, String> {
    let hard = optional_u32(value, "hard_limit_tokens", "model")?;
    let trigger = optional_u32(value, "compaction_trigger_tokens", "model")?;
    let output = optional_u32(value, "output_cap_tokens", "model")?;
    if hard == Some(0) || output == Some(0) {
        return Err("model: hard_limit_tokens and output_cap_tokens must be positive".to_string());
    }
    Ok((hard, trigger, output))
}
