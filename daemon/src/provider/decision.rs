use crate::json::Json;

use super::routing::{RouteDecision, RunRequest};
use super::types::ProviderKind;

pub fn decision_json(decision: &RouteDecision, request: &RunRequest) -> Json {
    let mut entries = base_entries(decision, request);
    entries.extend(zdr_entries(decision));
    entries.extend(fallback_entries(decision));
    entries.push(("routing_object".to_string(), routing_object(decision)));
    entries.push(("needs".to_string(), needs_json(request)));
    entries.extend(price_entries(decision));
    entries.push(("assembly".to_string(), assembly_json(request)));
    entries.push((
        "reasoning_effort".to_string(),
        Json::from(request.reasoning_effort.clone()),
    ));
    Json::Object(entries)
}

fn assembly_json(request: &RunRequest) -> Json {
    let assembly = super::prompt::assemble(request);
    Json::object(vec![
        (
            "stable_layers",
            Json::Array(
                assembly
                    .stable_layers
                    .iter()
                    .map(|name| Json::string(*name))
                    .collect(),
            ),
        ),
        (
            "volatile_context_layers",
            Json::from(
                request
                    .volatile_context
                    .iter()
                    .filter(|entry| !entry.is_empty())
                    .count(),
            ),
        ),
    ])
}

fn base_entries(decision: &RouteDecision, request: &RunRequest) -> Vec<(String, Json)> {
    vec![
        ("decision".to_string(), Json::string("routed")),
        ("rule_id".to_string(), Json::string(&decision.rule_id)),
        ("reason".to_string(), Json::string(&decision.reason)),
        (
            "difficulty".to_string(),
            Json::string(request.difficulty.as_str()),
        ),
        ("tier".to_string(), Json::string(decision.tier.as_str())),
        ("sticky".to_string(), Json::from(decision.sticky)),
        (
            "provider".to_string(),
            Json::string(&decision.provider.provider.id),
        ),
        (
            "provider_kind".to_string(),
            Json::string(decision.provider.provider.kind.as_str()),
        ),
        ("model".to_string(), Json::string(&decision.model.id)),
        ("variant".to_string(), Json::from(decision.variant.clone())),
        ("zdr".to_string(), Json::from(decision.zdr)),
    ]
}

fn zdr_entries(decision: &RouteDecision) -> Vec<(String, Json)> {
    if !decision.zdr {
        return vec![
            ("zdr_scope".to_string(), Json::Null),
            ("zdr_excludes".to_string(), Json::Null),
            ("zdr_note".to_string(), Json::Null),
        ];
    }
    vec![
        (
            "zdr_scope".to_string(),
            Json::string(decision.provider.zdr.scope.clone()),
        ),
        (
            "zdr_excludes".to_string(),
            Json::Array(
                decision
                    .provider
                    .zdr
                    .excludes
                    .iter()
                    .map(Json::string)
                    .collect(),
            ),
        ),
        (
            "zdr_note".to_string(),
            Json::string(&decision.provider.zdr.note),
        ),
    ]
}

fn fallback_entries(decision: &RouteDecision) -> Vec<(String, Json)> {
    vec![
        (
            "fallback_chain".to_string(),
            Json::Array(decision.fallback_chain.iter().map(Json::string).collect()),
        ),
        (
            "fallback_triggers".to_string(),
            Json::Array(
                decision
                    .fallback_triggers
                    .iter()
                    .map(Json::string)
                    .collect(),
            ),
        ),
        (
            "fallback_skipped".to_string(),
            Json::Array(
                decision
                    .skipped_fallbacks
                    .iter()
                    .map(Json::string)
                    .collect(),
            ),
        ),
    ]
}

fn routing_object(decision: &RouteDecision) -> Json {
    if decision.provider.provider.kind == ProviderKind::OpenRouter {
        decision.routing.provider_object()
    } else {
        Json::Null
    }
}

fn needs_json(request: &RunRequest) -> Json {
    Json::object(vec![
        ("tools", Json::from(request.needs.tools)),
        (
            "structured_outputs",
            Json::from(request.needs.structured_outputs),
        ),
        ("min_context", Json::from(request.needs.min_context)),
        ("modality", Json::from(request.needs.modality.clone())),
        ("streaming", Json::from(request.needs.streaming)),
    ])
}

fn price_entries(decision: &RouteDecision) -> Vec<(String, Json)> {
    vec![
        (
            "price_source".to_string(),
            Json::string(&decision.price_source),
        ),
        (
            "metadata_source".to_string(),
            Json::string(&decision.model.metadata_source),
        ),
        (
            "model_fetched_at".to_string(),
            Json::from(decision.model.fetched_at.clone()),
        ),
        (
            "pinned_note".to_string(),
            Json::from(decision.pinned_note.clone()),
        ),
    ]
}
