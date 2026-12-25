use crate::policy::config::PolicyFiles;
use crate::store::Store;

use super::off_peak::OffPeakDecision;
use super::policy_caps::remaining_cap;
use super::registry;
use super::routing::{PinnedRoute, RouteDecision, RunRequest, effective_routing, require_policy};
use super::selection::{capability_note, supports_needs};
use super::store_config::LoadedConfig;

/// Resolve the model the private surface warned about. Fallbacks are disabled:
/// a private run must not silently move to a provider the user was not shown.
pub(crate) fn resolve_pinned_route(
    config: &LoadedConfig,
    policy: &PolicyFiles,
    store: &Store,
    request: &RunRequest,
    pinned: &PinnedRoute,
) -> Result<RouteDecision, String> {
    require_policy(policy)?;
    let (provider, model) = pinned_target(config, pinned)?;
    let needs = request.effective_needs();
    check_pinned_needs(&provider, &model, &needs)?;
    let now = crate::time::now_rfc3339();
    let remaining = remaining_cap(&policy.config.caps, store, now.get(0..10).unwrap_or(&now))?;
    let mut routing = effective_routing(&provider, None, false, &model, remaining);
    routing.allow_fallbacks = false;
    let tier = model.tier;
    let price_source = model.pricing.source.clone();
    let capabilities = registry::model_capabilities(&provider.provider, &model);
    Ok(RouteDecision {
        rule_id: "private".to_string(),
        reason: "private run pinned to the chosen model; fallbacks are disabled so the provider warning stays exact".to_string(),
        provider,
        tier,
        sticky: true,
        variant: None,
        zdr: false,
        routing,
        fallback_chain: Vec::new(),
        fallback_triggers: Vec::new(),
        skipped_fallbacks: Vec::new(),
        capability_note: capability_note(&needs),
        price_source,
        pinned_note: config
            .router
            .pinned_notes
            .get(&pinned.provider_id)
            .cloned(),
        model,
        capabilities,
        off_peak: OffPeakDecision::RunNow,
        selected_role: None,
    })
}

fn pinned_target(
    config: &LoadedConfig,
    pinned: &PinnedRoute,
) -> Result<(super::types::ProviderRecord, super::types::ModelMetadata), String> {
    let provider = config
        .providers
        .get(&pinned.provider_id)
        .ok_or_else(|| format!("unknown provider {}", pinned.provider_id))?
        .clone();
    let model = provider
        .model(&pinned.model_id)
        .ok_or_else(|| {
            format!(
                "provider {} does not list model {}",
                pinned.provider_id, pinned.model_id
            )
        })?
        .clone();
    Ok((provider, model))
}

fn check_pinned_needs(
    provider: &super::types::ProviderRecord,
    model: &super::types::ModelMetadata,
    needs: &super::routing::CapabilityNeeds,
) -> Result<(), String> {
    supports_needs(provider, model, needs).map_err(|error| {
        if error.starts_with("vision_not_supported") {
            error
        } else {
            format!("pinned route rejected: {error}")
        }
    })
}
