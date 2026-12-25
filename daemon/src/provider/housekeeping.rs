//! Housekeeping routing. Every housekeeping step shares one budget policy per
//! run, prefers the cheapest available tier (local, then cheap) for non-private
//! runs, and never accepts an independent provider or model pin in router.json.

use std::path::Path;

use crate::json::Json;
use crate::policy::config::PolicyFiles;
use crate::store::Store;

use super::off_peak::OffPeakDecision;
use super::policy_caps::remaining_cap;
use super::registry;
use super::routing::{RouteDecision, effective_routing, require_policy};
use super::selection::{capability_note, provider_order};
use super::store_config::{LoadedConfig, load_config};
use super::types::{ModelMetadata, ProviderRecord, Tier};

pub const CONDENSER_STEP: &str = "condenser";
pub const HOUSEKEEPING_STEPS: &[&str] = &[CONDENSER_STEP];
pub const SELECTION_RULE: &str = "cheapest_available_tier";

/// Resolve the cheapest available route for one non-private housekeeping step.
/// The cheap tier is preferred, then local models, in router provider order.
pub fn resolve_housekeeping_route(
    config: &LoadedConfig,
    policy: &PolicyFiles,
    store: &Store,
    step: &str,
) -> Result<RouteDecision, String> {
    require_policy(policy)?;
    let order = provider_order(config);
    let (provider, model) = select_cheapest(config, &order).ok_or_else(|| {
        format!(
            "no cheap or local tier model is available for the {step} housekeeping route; Hutch will not route it silently to the run's main model"
        )
    })?;
    let now = crate::time::now_rfc3339();
    let remaining = remaining_cap(&policy.config.caps, store, now.get(0..10).unwrap_or(&now))?;
    let routing = effective_routing(provider, None, false, model, remaining);
    let tier = model.tier;
    let price_source = model.pricing.source.clone();
    let capabilities = registry::model_capabilities(&provider.provider, model);
    Ok(RouteDecision {
        rule_id: format!("housekeeping-{step}"),
        reason: format!(
            "housekeeping step {step} uses the cheapest available tier ({}); one budget policy per run, no independent pin",
            tier.as_str()
        ),
        provider: provider.clone(),
        model: model.clone(),
        tier,
        sticky: false,
        variant: None,
        zdr: false,
        routing,
        fallback_chain: Vec::new(),
        fallback_triggers: Vec::new(),
        skipped_fallbacks: Vec::new(),
        capability_note: capability_note(&super::routing::CapabilityNeeds::default()),
        price_source,
        pinned_note: None,
        capabilities,
        off_peak: OffPeakDecision::RunNow,
        selected_role: None,
    })
}

fn select_cheapest<'a>(
    config: &'a LoadedConfig,
    order: &[String],
) -> Option<(&'a ProviderRecord, &'a ModelMetadata)> {
    for tier in [Tier::Cheap, Tier::Local] {
        for provider_id in order {
            let record = config.providers.get(provider_id)?;
            if let Some(model) = record.models.iter().find(|model| model.tier == tier) {
                return Some((record, model));
            }
        }
    }
    None
}

/// The single inspectable daemon-side summary of effective housekeeping
/// routes and their shared run budget policy.
pub fn summary_json(app_data: &Path, store: &Store) -> Result<Json, String> {
    let config = load_config(app_data)?;
    let policy = PolicyFiles::load(app_data);
    Ok(routes_json(&config, &policy, store))
}

pub fn routes_json(config: &LoadedConfig, policy: &PolicyFiles, store: &Store) -> Json {
    let routes: Vec<Json> = HOUSEKEEPING_STEPS
        .iter()
        .map(|step| step_json(config, policy, store, step))
        .collect();
    Json::object(vec![
        ("available", Json::from(true)),
        ("source", Json::string("housekeeping_effective_routes")),
        ("selection", Json::string(SELECTION_RULE)),
        ("budget_policy", Json::string("one_per_run")),
        ("budget", budget_json(policy)),
        ("routes", Json::Array(routes)),
        (
            "private_runs",
            Json::object(vec![
                ("rule", Json::string("run_own_pinned_model_in_memory_only")),
                (
                    "detail",
                    Json::string(
                        "Private runs keep the run's own model for housekeeping, in memory only, with no second provider and the same run budget policy.",
                    ),
                ),
            ]),
        ),
    ])
}

fn step_json(config: &LoadedConfig, policy: &PolicyFiles, store: &Store, step: &str) -> Json {
    match resolve_housekeeping_route(config, policy, store, step) {
        Ok(route) => Json::object(vec![
            ("step", Json::string(step)),
            ("available", Json::from(true)),
            ("unavailable_reason", Json::Null),
            ("provider", Json::string(&route.provider.provider.id)),
            ("model", Json::string(&route.model.id)),
            ("tier", Json::string(route.tier.as_str())),
            ("selection", Json::string(SELECTION_RULE)),
            ("rule_id", Json::string(&route.rule_id)),
            ("reason", Json::string(&route.reason)),
            ("budget", budget_json(policy)),
        ]),
        Err(reason) => Json::object(vec![
            ("step", Json::string(step)),
            ("available", Json::from(false)),
            ("unavailable_reason", Json::string(reason)),
            ("provider", Json::Null),
            ("model", Json::Null),
            ("tier", Json::Null),
            ("selection", Json::string(SELECTION_RULE)),
            ("budget", budget_json(policy)),
        ]),
    }
}

fn budget_json(policy: &PolicyFiles) -> Json {
    let caps = &policy.config.caps;
    let classes = caps
        .per_action_class_usd
        .iter()
        .map(|(class, amount)| (class.as_str().to_string(), Json::from(*amount)))
        .collect();
    Json::object(vec![
        ("policy", Json::string("one_per_run")),
        ("source", Json::string("policy.json caps")),
        ("shared_with_run", Json::from(true)),
        ("independent_pin", Json::from(false)),
        ("available", Json::from(policy.config.available)),
        ("per_run_usd", Json::from(caps.per_run_usd)),
        ("per_day_usd", Json::from(caps.per_day_usd)),
        ("per_action_class_usd", Json::Object(classes)),
    ])
}

/// Route descriptor used in condense events and blocked-state records. It is
/// identical to the route summary fields for the same step.
pub fn route_descriptor(step: &str, route: Option<&RouteDecision>, policy: &PolicyFiles) -> Json {
    match route {
        Some(route) => Json::object(vec![
            ("step", Json::string(step)),
            ("provider", Json::string(&route.provider.provider.id)),
            ("model", Json::string(&route.model.id)),
            ("tier", Json::string(route.tier.as_str())),
            ("selection", Json::string(SELECTION_RULE)),
            ("budget", budget_json(policy)),
        ]),
        None => Json::object(vec![
            ("step", Json::string(step)),
            ("provider", Json::Null),
            ("model", Json::Null),
            ("tier", Json::Null),
            ("selection", Json::string(SELECTION_RULE)),
            ("budget", budget_json(policy)),
        ]),
    }
}
