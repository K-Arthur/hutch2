//! Route resolution: capability/role-aware model selection, variant/ZDR
//! checks, spend-bound routing objects and off-peak evaluation.

use crate::policy::config::PolicyFiles;
use crate::store::Store;

use super::effort::CanonicalEffort;
use super::off_peak::OffPeakDecision;
use super::policy_caps::remaining_cap;
use super::registry::{self, ModelCapabilities};
use super::roles::{ROLE_BACKGROUND_ROUTINE, SelectedRole};
use super::routing::{
    CapabilityNeeds, EffectiveRouting, RouteDecision, RunRequest, effective_routing, require_policy,
};
use super::selection::{
    capability_note, fallback_chain, provider_order, select_candidate, supports_needs,
};
use super::store_config::LoadedConfig;
use super::types::*;

struct RouteTarget {
    provider: ProviderRecord,
    model: ModelMetadata,
    sticky: bool,
    rule_id: String,
    reason: String,
}

struct RouteParts {
    variant: Option<String>,
    zdr: bool,
    routing: EffectiveRouting,
    fallback_chain: Vec<String>,
    fallback_triggers: Vec<String>,
    skipped_fallbacks: Vec<String>,
    capabilities: ModelCapabilities,
    off_peak: OffPeakDecision,
}

pub fn resolve_route(
    config: &LoadedConfig,
    policy: &PolicyFiles,
    store: &Store,
    request: &RunRequest,
) -> Result<RouteDecision, String> {
    require_policy(policy)?;
    validate_request_effort(request)?;
    let needs = request.effective_needs();
    let rule = find_rule(config, request)?;
    let choice = selected_choice(config, request);
    let order = provider_order(config);
    let selected_role = config.roles.select(request, &needs)?;
    let target = select_target(
        config,
        rule,
        &choice,
        &order,
        request,
        &needs,
        &selected_role,
    )?;
    let parts = route_parts(
        config,
        policy,
        store,
        request,
        &target,
        &choice,
        &selected_role,
    )?;
    let pinned_note = config
        .router
        .pinned_notes
        .get(&target.provider.provider.id)
        .cloned();
    Ok(RouteDecision {
        price_source: target.model.pricing.source.clone(),
        pinned_note,
        capability_note: capability_note(&needs),
        tier: target.model.tier,
        provider: target.provider,
        model: target.model,
        rule_id: target.rule_id,
        reason: target.reason,
        sticky: target.sticky,
        variant: parts.variant,
        zdr: parts.zdr,
        routing: parts.routing,
        fallback_chain: parts.fallback_chain,
        fallback_triggers: parts.fallback_triggers,
        skipped_fallbacks: parts.skipped_fallbacks,
        capabilities: parts.capabilities,
        off_peak: parts.off_peak,
        selected_role,
    })
}

fn validate_request_effort(request: &RunRequest) -> Result<(), String> {
    if let Some(raw) = request.reasoning_effort.as_deref() {
        CanonicalEffort::parse(raw)?;
    }
    Ok(())
}

fn selected_choice(config: &LoadedConfig, request: &RunRequest) -> BotChoice {
    config
        .router
        .bots
        .get(&request.bot_id)
        .cloned()
        .unwrap_or_default()
}

fn find_rule<'a>(
    config: &'a LoadedConfig,
    request: &RunRequest,
) -> Result<&'a DifficultyRule, String> {
    config
        .router
        .difficulty_rules
        .iter()
        .find(|rule| rule.difficulty == request.difficulty)
        .ok_or_else(|| {
            format!(
                "no difficulty rule for {} in router.json",
                request.difficulty.as_str()
            )
        })
}

fn select_target(
    config: &LoadedConfig,
    rule: &DifficultyRule,
    choice: &BotChoice,
    order: &[String],
    request: &RunRequest,
    needs: &CapabilityNeeds,
    selected_role: &Option<SelectedRole>,
) -> Result<RouteTarget, String> {
    if let Some(selected) = selected_role {
        let (provider, model, reason) = select_role_target(config, needs, selected)?;
        return Ok(RouteTarget {
            provider,
            model,
            sticky: true,
            rule_id: format!("role-{}", selected.role),
            reason,
        });
    }
    let (provider, model, sticky, reason) = select_candidate(config, order, rule, choice, request)?;
    Ok(RouteTarget {
        provider,
        model,
        sticky,
        rule_id: rule.id.clone(),
        reason,
    })
}

fn route_parts(
    config: &LoadedConfig,
    policy: &PolicyFiles,
    store: &Store,
    request: &RunRequest,
    target: &RouteTarget,
    choice: &BotChoice,
    selected_role: &Option<SelectedRole>,
) -> Result<RouteParts, String> {
    let variant = choose_variant(&target.provider, choice, request)?;
    let zdr = effective_zdr(&target.provider, choice, request)?;
    let off_peak = off_peak_decision(config, request, selected_role)?;
    let now = crate::time::now_rfc3339();
    let remaining = remaining_cap(&policy.config.caps, store, now.get(0..10).unwrap_or(&now))?;
    let routing = effective_routing(
        &target.provider,
        variant.as_deref(),
        zdr,
        &target.model,
        remaining,
    );
    let (fallback_chain, fallback_triggers, skipped_fallbacks) =
        fallback_chain(&target.provider, &target.model, request)?;
    let capabilities = registry::model_capabilities(&target.provider.provider, &target.model);
    let _ = super::effort::resolve_effort(&target.provider.provider, &target.model, request)?;
    Ok(RouteParts {
        variant,
        zdr,
        routing,
        fallback_chain,
        fallback_triggers,
        skipped_fallbacks,
        capabilities,
        off_peak,
    })
}

fn off_peak_decision(
    config: &LoadedConfig,
    request: &RunRequest,
    selected_role: &Option<SelectedRole>,
) -> Result<OffPeakDecision, String> {
    let task_key = request
        .task_class
        .clone()
        .or_else(|| selected_role.as_ref().map(|role| role.role.clone()))
        .unwrap_or_else(|| {
            if request.prefer_off_peak {
                ROLE_BACKGROUND_ROUTINE.to_string()
            } else {
                "interactive".to_string()
            }
        });
    let now_epoch = crate::scheduler::parse_utc(&crate::time::now_rfc3339()).unwrap_or(0);
    config
        .off_peak
        .evaluate(now_epoch, &task_key, request.prefer_off_peak)
}

fn select_role_target(
    config: &LoadedConfig,
    needs: &CapabilityNeeds,
    selected: &SelectedRole,
) -> Result<(ProviderRecord, ModelMetadata, String), String> {
    let provider = config
        .providers
        .get(&selected.route.provider)
        .ok_or_else(|| {
            format!(
                "role {} names unknown provider {}",
                selected.role, selected.route.provider
            )
        })?;
    let model = registry::find_model(&provider.models, &selected.route.model).ok_or_else(|| {
        format!(
            "role {} names model {} not declared by {}",
            selected.role, selected.route.model, selected.route.provider
        )
    })?;
    supports_needs(provider, model, needs).map_err(|error| {
        if error.starts_with("vision_not_supported") {
            format!("{error} (role {})", selected.role)
        } else {
            format!(
                "role {} route {}/{} rejected: {error}",
                selected.role, selected.route.provider, model.id
            )
        }
    })?;
    let reason = format!(
        "role {} routed to provider {} model {}",
        selected.role, provider.provider.id, model.id
    );
    Ok((provider.clone(), model.clone(), reason))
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
