use std::collections::BTreeMap;

use hutch_policy::{
    Action, ActionClass, Actor, ActorKind, Attachment, Context, Decision, Money, MoneyBasis,
    PolicyDecision, PolicyRequest, Target, TargetKind, Thread,
};

use crate::json::Json;
use crate::store::payload;

const SUMMARY_LIMIT: usize = 80;

#[derive(Clone, Debug)]
pub struct AcpPermission {
    pub session_id: Option<String>,
    pub source_approval_id: String,
    pub tool: String,
    pub summary: String,
    pub summary_truncated: bool,
    pub option_ids: Vec<String>,
    pub option_kinds: Vec<String>,
}

pub fn parse_permission(params: &Json) -> Result<AcpPermission, String> {
    let session_id = params
        .get("sessionId")
        .and_then(Json::as_str)
        .map(str::to_string);
    let tool_call = params
        .get("toolCall")
        .ok_or_else(|| "permission request has no toolCall".to_string())?;
    let source_approval_id = tool_call
        .get("toolCallId")
        .and_then(Json::as_str)
        .ok_or_else(|| "permission request has no toolCallId".to_string())?
        .to_string();
    let tool = tool_call
        .get("rawInput")
        .and_then(|input| input.get("tool"))
        .and_then(Json::as_str)
        .ok_or_else(|| "permission request has no rawInput.tool".to_string())?
        .to_string();
    let summary = summary_text(tool_call);
    let summary_truncated =
        summary.len() >= SUMMARY_LIMIT || summary.ends_with('…') || summary.ends_with("...");
    let (option_ids, option_kinds) = options(params)?;
    Ok(AcpPermission {
        session_id,
        source_approval_id,
        tool,
        summary,
        summary_truncated,
        option_ids,
        option_kinds,
    })
}

fn summary_text(tool_call: &Json) -> String {
    let Some(items) = tool_call.get("content").and_then(Json::as_array) else {
        return String::new();
    };
    let parts = items
        .iter()
        .filter_map(|item| {
            item.get("content")
                .and_then(|content| content.get("text"))
                .and_then(Json::as_str)
        })
        .collect::<Vec<_>>();
    parts.join("\n")
}

fn options(params: &Json) -> Result<(Vec<String>, Vec<String>), String> {
    let items = params
        .get("options")
        .and_then(Json::as_array)
        .ok_or_else(|| "permission request has no options".to_string())?;
    let mut ids = Vec::new();
    let mut kinds = Vec::new();
    for item in items {
        let id = item
            .get("optionId")
            .and_then(Json::as_str)
            .ok_or_else(|| "permission option has no optionId".to_string())?;
        let kind = item.get("kind").and_then(Json::as_str).unwrap_or("unknown");
        ids.push(id.to_string());
        kinds.push(kind.to_string());
    }
    Ok((ids, kinds))
}

pub fn action_from_permission(permission: &AcpPermission, prompt: &str) -> Action {
    let (class, kind, value) = classify(&permission.tool, &permission.summary);
    Action {
        class,
        tool: permission.tool.clone(),
        target: Target {
            kind,
            value,
            display: Some(permission.summary.clone()),
        },
        intent: prompt.to_string(),
        content_summary: Some(permission.summary.clone()),
        recipients: recipients(class, &permission.summary),
        attachments: Vec::<Attachment>::new(),
        amount: None,
        reversible: matches!(
            class,
            ActionClass::Read | ActionClass::Write | ActionClass::Network
        ),
    }
}

fn classify(tool: &str, summary: &str) -> (ActionClass, TargetKind, String) {
    match tool {
        "http_request" => {
            let method = first_field(summary, "method").unwrap_or_default();
            let class = if matches!(
                method.to_ascii_uppercase().as_str(),
                "POST" | "PUT" | "PATCH"
            ) {
                ActionClass::Send
            } else {
                ActionClass::Network
            };
            let target = field(summary, "url").unwrap_or_else(|| summary.to_string());
            (class, TargetKind::Url, target)
        }
        "shell" => {
            let command = field(summary, "command").unwrap_or_else(|| summary.to_string());
            let class = if command.split_whitespace().next() == Some("rm") {
                ActionClass::Delete
            } else {
                ActionClass::Execute
            };
            (class, TargetKind::Command, command)
        }
        "read_file" | "list_dir" | "glob" | "grep" => {
            let target = field(summary, "path").unwrap_or_else(|| summary.to_string());
            (ActionClass::Read, TargetKind::Path, target)
        }
        "write_file" | "edit_file" | "create_file" => {
            let target = field(summary, "path").unwrap_or_else(|| summary.to_string());
            (ActionClass::Write, TargetKind::Path, target)
        }
        "web_fetch" | "fetch" => {
            let target = field(summary, "url").unwrap_or_else(|| summary.to_string());
            (ActionClass::Network, TargetKind::Url, target)
        }
        _ => (ActionClass::Other, TargetKind::Other, summary.to_string()),
    }
}

fn first_field(summary: &str, name: &str) -> Option<String> {
    field(summary, name)?
        .split(',')
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn field(summary: &str, name: &str) -> Option<String> {
    let lower = summary.to_ascii_lowercase();
    let needle = format!("{name}:");
    let start = lower.find(&needle)? + needle.len();
    let value = summary[start..].trim();
    if value.is_empty() {
        return None;
    }
    Some(value.trim_end_matches([',', ';']).trim().to_string())
}

fn recipients(class: ActionClass, summary: &str) -> Vec<String> {
    if class != ActionClass::Send {
        return Vec::new();
    }
    let Some(value) = field(summary, "to").or_else(|| field(summary, "recipient")) else {
        return Vec::new();
    };
    value
        .split([',', ';'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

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
