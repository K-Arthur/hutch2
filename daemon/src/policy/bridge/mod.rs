use std::collections::BTreeMap;

use hutch_policy::{
    Action, ActionClass, Actor, ActorKind, Context, Decision, Money, MoneyBasis, PolicyDecision,
    PolicyRequest, Thread,
};

use crate::json::Json;
use crate::store::payload;

mod permission;
mod permission_identity;
mod summary;
pub use permission::{AcpPermission, action_from_permission, parse_permission};

pub struct RequestFacts<'a> {
    pub run_id: &'a str,
    pub session_id: Option<&'a str>,
    pub bot_id: &'a str,
    pub profile_id: Option<String>,
    pub prompt: &'a str,
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
    pub workspace: &'a str,
    pub cost_so_far: Money,
    pub policy_version: &'a str,
    pub now: &'a str,
    pub request_id: &'a str,
    pub thread: Option<Thread>,
}

pub fn build_request(permission: &AcpPermission, facts: &RequestFacts<'_>) -> PolicyRequest {
    let action = action_from_permission(permission, facts.prompt);
    build_request_from_action(action, facts)
}

pub fn build_request_from_action(action: Action, facts: &RequestFacts<'_>) -> PolicyRequest {
    PolicyRequest {
        request_id: facts.request_id.to_string(),
        requested_at: facts.now.to_string(),
        actor: Actor {
            kind: ActorKind::Bot,
            id: facts.bot_id.to_string(),
            bot_id: Some(facts.bot_id.to_string()),
            profile_id: facts.profile_id.clone(),
            display: None,
        },
        action,
        context: Context {
            run_id: facts.run_id.to_string(),
            session_id: facts.session_id.map(str::to_string),
            backend: Some("zeroclaw".to_string()),
            workspace: facts.workspace.to_string(),
            provider: facts.provider.map(str::to_string),
            model: facts.model.map(str::to_string),
            standing_rule_id: None,
            thread: facts.thread.clone(),
            cost_so_far: facts.cost_so_far,
            policy_version: facts.policy_version.to_string(),
        },
    }
}

pub fn money_json(money: Money) -> Json {
    Json::object(vec![
        ("known", Json::from(money.known)),
        ("amount_usd", Json::from(money.amount_usd)),
        ("basis", Json::string(money.basis.as_str())),
    ])
}

pub fn payload_money(money: Money) -> payload::Money {
    payload::Money {
        known: money.known,
        amount_usd: money.amount_usd,
        basis: money.basis.as_str(),
    }
}

pub fn money_from_json(value: Option<&Json>) -> Money {
    let Some(value) = value else {
        return Money::unknown();
    };
    let known = value.get("known").and_then(Json::as_bool).unwrap_or(false);
    let amount_usd = value.get("amount_usd").and_then(Json::as_f64);
    let basis = match value.get("basis").and_then(Json::as_str) {
        Some("hutch_computed") => MoneyBasis::HutchComputed,
        Some("provider_reported") => MoneyBasis::ProviderReported,
        _ => MoneyBasis::Unknown,
    };
    Money {
        known,
        amount_usd,
        basis,
    }
}

pub fn decision_json(decision: &PolicyDecision) -> Json {
    let approval = match &decision.approval {
        Some(approval) => Json::object(vec![
            ("required", Json::from(approval.required)),
            (
                "options",
                Json::Array(
                    approval
                        .options
                        .iter()
                        .map(|option| Json::string(option.as_str()))
                        .collect(),
                ),
            ),
            ("expires_at", Json::string(&approval.expires_at)),
            ("park_ttl_seconds", Json::from(approval.park_ttl_seconds)),
        ]),
        None => Json::Null,
    };
    let effective_profile = match decision.effective_profile {
        Some(profile) => Json::object(vec![
            ("tier", Json::string(profile.tier.as_str())),
            ("narrows_only", Json::from(profile.narrows_only)),
        ]),
        None => Json::Null,
    };
    Json::object(vec![
        ("decision_id", Json::string(&decision.decision_id)),
        ("request_id", Json::string(&decision.request_id)),
        ("decision", Json::string(decision.decision.as_str())),
        ("reason_code", Json::string(decision.reason_code.as_str())),
        ("explanation", Json::string(&decision.explanation)),
        ("decided_at", Json::string(&decision.decided_at)),
        ("policy_version", Json::string(&decision.policy_version)),
        ("matched_rule", matched_rule_json(decision)),
        ("approval", approval),
        ("effective_profile", effective_profile),
        (
            "receipt",
            Json::object(vec![
                ("recorded", Json::from(decision.receipt.recorded)),
                ("event_id", Json::from(decision.receipt.event_id.clone())),
            ]),
        ),
    ])
}

fn matched_rule_json(decision: &PolicyDecision) -> Json {
    let rule = &decision.matched_rule;
    let scope = match &rule.scope {
        Some(scope) => Json::object(vec![
            ("kind", Json::string(scope.kind.as_str())),
            ("value", Json::string(&scope.value)),
        ]),
        None => Json::Null,
    };
    Json::object(vec![
        ("kind", Json::string(rule.kind.as_str())),
        ("id", Json::from(rule.id.clone())),
        ("scope", scope),
    ])
}

pub fn acp_response(
    decision: Decision,
    option_ids: &[String],
    option_kinds: &[String],
) -> Result<Json, String> {
    let wanted = if decision == Decision::Allow {
        "allow_once"
    } else {
        "reject_once"
    };
    let fallback = if decision == Decision::Allow {
        "allow-once"
    } else {
        "reject-once"
    };
    let index = option_kinds
        .iter()
        .position(|kind| kind == wanted)
        .or_else(|| option_ids.iter().position(|id| id.as_str() == fallback));
    let Some(index) = index else {
        return Err(format!(
            "ACP options {option_ids:?} have no {wanted} option"
        ));
    };
    Ok(Json::object(vec![(
        "outcome",
        Json::object(vec![
            ("outcome", Json::string("selected")),
            ("optionId", Json::string(&option_ids[index])),
        ]),
    )]))
}

pub fn profile_options_for_decision(decision: &PolicyDecision) -> Vec<String> {
    decision
        .approval
        .as_ref()
        .map(|approval| {
            approval
                .options
                .iter()
                .map(|option| option.as_str().to_string())
                .collect()
        })
        .unwrap_or_default()
}

pub fn class_map_from_json(value: &Json) -> BTreeMap<ActionClass, Money> {
    let mut map = BTreeMap::new();
    if let Some(entries) = value.as_object() {
        for (name, money) in entries {
            if let Some(class) = ActionClass::parse(name) {
                map.insert(class, money_from_json(Some(money)));
            }
        }
    }
    map
}
