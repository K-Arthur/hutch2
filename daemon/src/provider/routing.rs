use crate::json::Json;
use crate::policy::config::PolicyFiles;
use crate::store::Store;

use super::policy_caps::{clamp_max_price, remaining_cap};
use super::selection::{capability_note, fallback_chain, provider_order, select_candidate};
use super::store_config::LoadedConfig;
use super::types::*;

#[derive(Clone, Debug, Default)]
pub struct CapabilityNeeds {
    pub tools: bool,
    pub structured_outputs: bool,
    pub min_context: Option<u32>,
    pub modality: Option<String>,
    pub streaming: bool,
    pub persistent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedRoute {
    pub provider_id: String,
    pub model_id: String,
}

pub const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 256;

/// Explicit output ceiling for one outbound provider request. Zero means the
/// caller did not choose a ceiling and receives the router default; every
/// ceiling is then bounded by the selected model's declared output maximum.
pub fn output_ceiling(configured: u32, model_max: u32) -> u32 {
    let requested = if configured == 0 {
        DEFAULT_MAX_OUTPUT_TOKENS
    } else {
        configured
    };
    requested.min(model_max.max(1)).max(1)
}

#[derive(Clone, Debug)]
pub struct RunRequest {
    pub bot_id: String,
    pub prompt: String,
    pub system: String,
    pub memory: String,
    pub skills: String,
    pub private: bool,
    pub volatile_context: Vec<String>,
    pub difficulty: Difficulty,
    pub needs: CapabilityNeeds,
    pub user_visible: bool,
    pub zdr: bool,
    pub variant: Option<String>,
    pub max_tokens: u32,
    pub reasoning_effort: Option<String>,
    pub handoff: Option<crate::bots::handoff::Handoff>,
}

impl RunRequest {
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            bot_id: "default".to_string(),
            prompt: prompt.into(),
            system: String::new(),
            memory: String::new(),
            skills: String::new(),
            private: false,
            volatile_context: Vec::new(),
            difficulty: Difficulty::Standard,
            needs: CapabilityNeeds::default(),
            user_visible: true,
            zdr: false,
            variant: None,
            max_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
            reasoning_effort: None,
            handoff: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EffectiveRouting {
    pub order: Vec<String>,
    pub only: Vec<String>,
    pub ignore: Vec<String>,
    pub sort: String,
    pub max_price: MaxPrice,
    pub allow_fallbacks: bool,
    pub zdr_flag: Option<String>,
    pub quantizations: Option<Vec<String>>,
}

impl EffectiveRouting {
    pub fn provider_object(&self) -> Json {
        let mut entries: Vec<(String, Json)> = Vec::new();
        for (name, values) in [
            ("order", &self.order),
            ("only", &self.only),
            ("ignore", &self.ignore),
        ] {
            if !values.is_empty() {
                entries.push((
                    name.to_string(),
                    Json::Array(values.iter().map(Json::string).collect()),
                ));
            }
        }
        entries.push(("sort".to_string(), Json::string(&self.sort)));
        if let Some(max_price) = max_price_json(&self.max_price) {
            entries.push(("max_price".to_string(), max_price));
        }
        entries.push(("data_collection".to_string(), Json::string("deny")));
        entries.push(("require_parameters".to_string(), Json::from(true)));
        entries.push((
            "allow_fallbacks".to_string(),
            Json::from(self.allow_fallbacks),
        ));
        if let Some(flag) = &self.zdr_flag {
            entries.push((flag.clone(), Json::from(true)));
        }
        if let Some(quantizations) = &self.quantizations {
            entries.push((
                "quantizations".to_string(),
                Json::Array(quantizations.iter().map(Json::string).collect()),
            ));
        }
        Json::Object(entries)
    }
}

fn max_price_json(max_price: &MaxPrice) -> Option<Json> {
    let mut entries = Vec::new();
    if let Some(value) = max_price.prompt {
        entries.push(("prompt".to_string(), Json::from(value)));
    }
    if let Some(value) = max_price.completion {
        entries.push(("completion".to_string(), Json::from(value)));
    }
    if let Some(value) = max_price.request {
        entries.push(("request".to_string(), Json::from(value)));
    }
    (!entries.is_empty()).then_some(Json::Object(entries))
}

#[derive(Clone, Debug)]
pub struct RouteDecision {
    pub provider: ProviderRecord,
    pub model: ModelMetadata,
    pub rule_id: String,
    pub reason: String,
    pub tier: Tier,
    pub sticky: bool,
    pub variant: Option<String>,
    pub zdr: bool,
    pub routing: EffectiveRouting,
    pub fallback_chain: Vec<String>,
    pub fallback_triggers: Vec<String>,
    pub skipped_fallbacks: Vec<String>,
    pub capability_note: String,
    pub price_source: String,
    pub pinned_note: Option<String>,
}

pub fn resolve_route(
    config: &LoadedConfig,
    policy: &PolicyFiles,
    store: &Store,
    request: &RunRequest,
) -> Result<RouteDecision, String> {
    require_policy(policy)?;
    let rule = config
        .router
        .difficulty_rules
        .iter()
        .find(|rule| rule.difficulty == request.difficulty)
        .ok_or_else(|| {
            format!(
                "no difficulty rule for {} in router.json",
                request.difficulty.as_str()
            )
        })?;
    let choice = config
        .router
        .bots
        .get(&request.bot_id)
        .cloned()
        .unwrap_or_default();
    let order = provider_order(config);
    let (provider, model, sticky, reason) =
        select_candidate(config, &order, rule, &choice, request)?;
    let variant = choose_variant(&provider, &choice, request)?;
    let zdr = effective_zdr(&provider, &choice, request)?;
    let day = crate::time::now_rfc3339();
    let remaining = remaining_cap(&policy.config.caps, store, day.get(0..10).unwrap_or(&day))?;
    let routing = effective_routing(&provider, variant.as_deref(), zdr, &model, remaining);
    let (fallback_chain, fallback_triggers, skipped_fallbacks) =
        fallback_chain(&provider, &model, request)?;
    let tier = model.tier;
    Ok(RouteDecision {
        price_source: model.pricing.source.clone(),
        pinned_note: config
            .router
            .pinned_notes
            .get(&provider.provider.id)
            .cloned(),
        capability_note: capability_note(&request.needs),
        provider,
        model,
        rule_id: rule.id.clone(),
        reason,
        tier,
        sticky,
        variant,
        zdr,
        routing,
        fallback_chain,
        fallback_triggers,
        skipped_fallbacks,
    })
}

pub(super) fn require_policy(policy: &PolicyFiles) -> Result<(), String> {
    if policy.config.available {
        return Ok(());
    }
    Err(format!(
        "policy is unavailable; provider max_price cannot be bounded: {}",
        policy
            .config
            .unavailable_reason
            .as_deref()
            .unwrap_or("no reason recorded")
    ))
}

fn choose_variant(
    provider: &ProviderRecord,
    choice: &BotChoice,
    request: &RunRequest,
) -> Result<Option<String>, String> {
    let variant = request.variant.clone().or_else(|| choice.variant.clone());
    let Some(variant) = variant else {
        return Ok(None);
    };
    if provider.provider.kind != ProviderKind::OpenRouter {
        return Err(format!(
            "provider {} does not support variant {variant}",
            provider.provider.id
        ));
    }
    let declared = provider
        .variants
        .get(&variant)
        .ok_or_else(|| format!("unknown variant {variant}"))?;
    if !declared.enabled {
        return Err(format!(
            "variant {variant} is disabled for {}",
            provider.provider.id
        ));
    }
    if variant == ":free" && request.user_visible {
        return Err(
            ":free may not be assigned to a user-visible run; its rate limits can stall real work"
                .to_string(),
        );
    }
    Ok(Some(variant))
}

fn effective_zdr(
    provider: &ProviderRecord,
    choice: &BotChoice,
    request: &RunRequest,
) -> Result<bool, String> {
    let requested = request.zdr || choice.zdr == Some(true);
    if !requested {
        return Ok(false);
    }
    if !provider.zdr.enabled {
        return Err(format!(
            "provider {} does not offer ZDR",
            provider.provider.id
        ));
    }
    if provider.zdr.enforcement == ZdrEnforcement::PerBot && choice.zdr != Some(true) {
        return Err(format!(
            "provider {} enforces ZDR per bot; set zdr true on bot {}",
            provider.provider.id, request.bot_id
        ));
    }
    if provider.provider.kind != ProviderKind::OpenRouter || provider.zdr.provider_flag.is_none() {
        return Err(format!(
            "provider {} cannot honour the ZDR flag",
            provider.provider.id
        ));
    }
    Ok(true)
}

pub(super) fn effective_routing(
    provider: &ProviderRecord,
    variant: Option<&str>,
    zdr: bool,
    model: &ModelMetadata,
    remaining: Option<f64>,
) -> EffectiveRouting {
    let mut routing = provider.routing.clone();
    match variant {
        Some(":floor") => routing.sort = "price".to_string(),
        Some(":nitro") => routing.sort = "throughput".to_string(),
        _ => {}
    }
    EffectiveRouting {
        max_price: clamp_max_price(
            &routing.max_price,
            remaining,
            model.context_length,
            model.max_output_tokens,
        ),
        order: routing.order,
        only: routing.only,
        ignore: routing.ignore,
        sort: routing.sort,
        allow_fallbacks: routing.allow_fallbacks,
        zdr_flag: if zdr {
            provider.zdr.provider_flag.clone()
        } else {
            None
        },
        quantizations: (provider.provider.kind == ProviderKind::OpenRouter
            && super::deepseek::is_deepseek_route(&provider.provider.id, &model.id))
        .then(|| {
            super::deepseek::ALLOWED_QUANTIZATIONS
                .iter()
                .map(|value| (*value).to_string())
                .collect()
        }),
    }
}
