use serde_json::{Value, json};

use super::batching;
use super::consequence;
use super::cost;
use super::presentation;
use super::recommend;
use super::records;
use super::settings::Settings;
use super::what;
use super::why;

pub fn build_card(approval: &Value, detail: &Value, settings: &Settings) -> Result<Value, String> {
    let (approval_id, run_id) = identifiers(approval)?;
    let (request_event, payload) = request_and_payload(detail, approval_id)?;
    let fields = Fields::from(approval, payload);
    let policy_event =
        records::find_policy_record(detail, approval_id, fields.decision_id.as_deref());
    let policy = policy_decision(policy_event);
    let options = options(payload, policy);
    let options_present = options_present(payload, policy);
    let policy_reason = policy_reason_for(&fields);
    let cost = cost::summarize(detail);
    let tool_proposed = records::find_tool_proposed(detail, approval_id, request_event);
    let run_started = records::find_run_started(detail);
    let what = build_what(payload, tool_proposed, run_started);
    let state = state_of(approval);
    let assessed = assess(
        detail,
        approval_id,
        state,
        request_event,
        policy_event,
        policy,
        &fields,
        &options,
        options_present,
        &cost,
        policy_reason.as_deref(),
        settings,
        tool_proposed,
        run_started,
    );
    let mut card = identity_json(
        approval,
        approval_id,
        run_id,
        &fields,
        policy_reason,
        run_started,
    );
    finish_card(&mut card, detail, &fields, what, assessed, options, &cost);
    apply_computer_fields(&mut card, approval, payload, settings);
    Ok(card)
}

fn apply_computer_fields(card: &mut Value, approval: &Value, payload: &Value, settings: &Settings) {
    let batching = card.get("batching").cloned().unwrap_or(Value::Null);
    let (kind, computer, batching) = computer_parts(approval, payload, batching, settings);
    let Some(map) = card.as_object_mut() else {
        return;
    };
    map.insert("kind".to_string(), kind);
    map.insert("computer".to_string(), computer);
    map.insert("batching".to_string(), batching);
}

fn finish_card(
    card: &mut Value,
    detail: &Value,
    fields: &Fields,
    what: Value,
    assessed: Assessed,
    options: Vec<String>,
    cost: &cost::CostSummary,
) {
    let sensitive = what.get("sensitive").cloned().unwrap_or(Value::Null);
    let risk = presentation::risk_json(&fields.class);
    let scope = presentation::scope_text(
        &fields.target_kind,
        &fields.target_value,
        fields.command.as_deref(),
    );
    let interpretation = json!({
        "options": options,
        "run_state": detail.get("run").and_then(|run| run.get("state")).cloned().unwrap_or(Value::Null),
        "settled_reason": batching::settled_reason(assessed.state_record.as_ref()),
        "what": what,
        "why": assessed.why,
        "cost": cost.to_json(),
        "consequence": assessed.consequence,
        "recommendation": assessed.recommendation,
        "batching": assessed.batching,
        "risk": risk,
        "scope": scope,
        "sensitive": sensitive,
        "trace": assessed.trace,
    });
    if let (Some(target), Some(source)) = (card.as_object_mut(), interpretation.as_object()) {
        target.extend(source.clone());
    }
}

fn computer_parts(
    approval: &Value,
    payload: &Value,
    batching: Value,
    settings: &Settings,
) -> (Value, Value, Value) {
    let kind = approval
        .get("kind")
        .or_else(|| payload.get("kind"))
        .cloned()
        .unwrap_or(Value::Null);
    let computer = approval
        .get("computer")
        .or_else(|| payload.get("computer"))
        .cloned()
        .unwrap_or(Value::Null);
    let batching = if kind.as_str() == Some("computer") {
        json!({
            "low_risk": false,
            "batched": false,
            "text": "Interrupts now — shows the page",
            "reason": "a computer approval shows the picture and is never batched",
            "setting": settings.batch_low_risk,
        })
    } else {
        batching
    };
    (kind, computer, batching)
}

fn state_of(approval: &Value) -> &str {
    approval
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("pending")
}

fn policy_reason_for(fields: &Fields) -> Option<String> {
    fields.policy_reason.clone()
}

fn build_what(
    payload: &Value,
    tool_proposed: Option<&Value>,
    run_started: Option<&Value>,
) -> Value {
    what::build(&what::Proposal {
        request_payload: payload,
        tool_proposed,
        run_started,
    })
}

fn request_and_payload<'a>(
    detail: &'a Value,
    approval_id: &str,
) -> Result<(&'a Value, &'a Value), String> {
    let event = records::find_request(detail, approval_id).ok_or_else(|| {
        "the store has no approval.requested record for this approval".to_string()
    })?;
    let payload = event
        .get("payload")
        .ok_or_else(|| "approval.requested has no payload".to_string())?;
    Ok((event, payload))
}

struct Assessed {
    why: Value,
    consequence: Value,
    recommendation: Value,
    batching: Value,
    trace: Value,
    state_record: Option<Value>,
}

#[allow(clippy::too_many_arguments)]
fn assess(
    detail: &Value,
    approval_id: &str,
    state: &str,
    request_event: &Value,
    policy_event: Option<&Value>,
    policy: Option<&Value>,
    fields: &Fields,
    options: &[String],
    options_present: bool,
    cost: &cost::CostSummary,
    policy_reason: Option<&str>,
    settings: &Settings,
    tool_proposed: Option<&Value>,
    run_started: Option<&Value>,
) -> Assessed {
    let state_record = records::find_state_record(detail, approval_id, state);
    let why = why::build(
        policy,
        policy_reason,
        fields.decision_id.as_deref(),
        policy_event,
    );
    let facts = consequence::Facts {
        class: &fields.class,
        tool: &fields.tool,
        target_kind: &fields.target_kind,
        target_value: &fields.target_value,
        command: fields.command.as_deref(),
        summary: &fields.summary,
        options,
        options_present,
    };
    let consequence = consequence::build(&facts);
    let recommendation = recommend::recommend(policy, &fields.class, options, cost);
    let batching = batching::build_batching(&fields.class, policy, settings);
    let trace = batching::build_trace(
        request_event,
        policy_event,
        tool_proposed,
        run_started,
        state_record,
        detail,
    );
    Assessed {
        why,
        consequence,
        recommendation,
        batching,
        trace,
        state_record: state_record.cloned(),
    }
}

struct Fields {
    class: String,
    tool: String,
    target_kind: String,
    target_value: String,
    command: Option<String>,
    summary: String,
    summary_truncated: bool,
    policy_reason: Option<String>,
    decision_id: Option<String>,
    requested_at: Value,
    expires_at: Value,
}

impl Fields {
    fn from(approval: &Value, payload: &Value) -> Self {
        Self {
            class: records::nested_text(payload, "action", "class").unwrap_or_default(),
            tool: records::nested_text(payload, "action", "tool").unwrap_or_default(),
            target_kind: records::nested_text(payload, "target", "kind").unwrap_or_default(),
            target_value: records::nested_text(payload, "target", "value").unwrap_or_default(),
            command: records::text(payload, "command"),
            summary: records::text_or(payload, "summary"),
            summary_truncated: payload
                .get("summary_truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            policy_reason: records::text(approval, "policy_reason"),
            decision_id: records::text(approval, "decision_id"),
            requested_at: approval.get("requested_at").cloned().unwrap_or(Value::Null),
            expires_at: approval.get("expires_at").cloned().unwrap_or(Value::Null),
        }
    }
}

fn identifiers(approval: &Value) -> Result<(&str, &str), String> {
    let id = approval
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "approval has no id".to_string())?;
    let run_id = approval
        .get("run_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "approval has no run_id".to_string())?;
    Ok((id, run_id))
}

fn policy_decision(event: Option<&Value>) -> Option<&Value> {
    let event = event?;
    if let Some(decision) = event
        .get("payload")
        .and_then(|payload| payload.get("decision"))
    {
        return Some(decision);
    }
    event.get("raw").and_then(|raw| raw.get("decision"))
}

fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn options(payload: &Value, policy: Option<&Value>) -> Vec<String> {
    let request_options = string_list(payload, "options");
    if !request_options.is_empty() {
        return request_options;
    }
    policy
        .and_then(|decision| decision.get("approval"))
        .map(|approval| string_list(approval, "options"))
        .unwrap_or_default()
}

fn options_present(payload: &Value, policy: Option<&Value>) -> bool {
    payload.get("options").is_some()
        || policy
            .and_then(|decision| decision.get("approval"))
            .is_some_and(|approval| approval.get("options").is_some())
}

fn identity_json(
    approval: &Value,
    approval_id: &str,
    run_id: &str,
    fields: &Fields,
    policy_reason: Option<String>,
    run_started: Option<&Value>,
) -> Value {
    let run = run_started.and_then(|event| event.get("payload"));
    let field = |key: &str| {
        run.and_then(|payload| payload.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    json!({
        "id": approval_id,
        "run_id": run_id,
        "state": approval.get("state").cloned().unwrap_or_else(|| json!("pending")),
        "decidable": approval.get("state").and_then(Value::as_str).unwrap_or("pending") == "pending",
        "decision": approval.get("decision").cloned().unwrap_or(Value::Null),
        "decided_at": approval.get("decided_at").cloned().unwrap_or(Value::Null),
        "standing_rule_id": approval.get("standing_rule_id").cloned().unwrap_or(Value::Null),
        "requested_at": fields.requested_at,
        "expires_at": fields.expires_at,
        "action_class": fields.class,
        "action_tool": fields.tool,
        "target_kind": fields.target_kind,
        "target_value": fields.target_value,
        "command": fields.command,
        "summary": fields.summary,
        "summary_truncated": fields.summary_truncated,
        "policy_reason": policy_reason,
        "decision_id": fields.decision_id,
        "prompt": field("prompt"),
        "bot_id": field("bot_id"),
        "model": field("model"),
        "provider": field("provider"),
        "backend": field("backend"),
    })
}
