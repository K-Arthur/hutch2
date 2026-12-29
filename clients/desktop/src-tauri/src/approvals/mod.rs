mod batching;
mod card;
mod compact;
mod consequence;
mod cost;
mod presentation;
mod private_approval_card;
mod recommend;
mod records;
mod redact;
mod regret;
mod settings;
mod shot;
mod view;
mod what;
mod why;

use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::commands_run::client_wait;

const DECISION_TIMEOUT: Duration = Duration::from_secs(10);

/// Builds one private approval card from live in-memory approval data.
pub(crate) fn private_card(approval: &Value, detail: Option<&Value>) -> Value {
    private_approval_card::build(approval, detail)
}

#[tauri::command(async)]
pub fn approvals_view(
    practice: Option<bool>,
    scope: Option<String>,
    focus: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if practice.unwrap_or(false) {
        let slot = state
            .practice
            .lock()
            .map_err(|error| format!("the practice slot is unavailable: {error}"))?;
        let session = slot
            .as_ref()
            .ok_or_else(|| "There is no active practice approval.".to_string())?;
        let mut view = view::build_view(
            session.client(),
            session.app_data(),
            scope.as_deref(),
            focus.as_deref(),
        )?;
        if let Some(map) = view.as_object_mut() {
            map.insert("practice".to_string(), json!(true));
            map.insert("source".to_string(), json!("practice_store"));
        }
        return Ok(view);
    }
    let client = client_wait(&state, Duration::from_secs(2))?;
    view::build_view(&client, &state.app_data, scope.as_deref(), focus.as_deref())
}

#[tauri::command(async)]
pub fn set_approval_settings(
    batch_low_risk: bool,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    settings::save(&state.app_data, settings::Settings { batch_low_risk })
}

#[tauri::command(async)]
pub fn approval_decide(
    approval_id: String,
    decision: String,
    practice: Option<bool>,
    standing_rule: Option<Value>,
    state: State<'_, AppState>,
) -> Value {
    if let Some(error) = decision_error(&decision, standing_rule.as_ref()) {
        return error;
    }
    if practice.unwrap_or(false) {
        return practice_decision(&state, &approval_id, &decision, standing_rule.as_ref());
    }
    let client = match client_wait(&state, Duration::from_secs(2)) {
        Ok(client) => client,
        Err(message) => {
            return json!({
                "ok": false,
                "error": {
                    "status": 503,
                    "code": "channel_unavailable",
                    "message": message,
                    "retryable": true,
                    "details": Value::Null,
                }
            });
        }
    };
    let path = format!("/v1/approvals/{approval_id}/decision");
    let body = decision_body(&decision, standing_rule.as_ref());
    match client.request_problem("POST", &path, Some(&body), DECISION_TIMEOUT) {
        Ok(approval) => json!({ "ok": true, "approval": approval }),
        Err(problem) => json!({ "ok": false, "error": problem.to_json() }),
    }
}

fn decision_error_payload(code: &str, message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "error": {
            "status": 400,
            "code": code,
            "message": message.into(),
            "retryable": false,
            "details": Value::Null,
        }
    })
}

fn decision_error(decision: &str, standing_rule: Option<&Value>) -> Option<Value> {
    if !matches!(
        decision,
        "approve_once" | "approve_class" | "allow_run" | "deny"
    ) {
        return Some(decision_error_payload(
            "invalid_decision",
            format!("unknown approval decision {decision}"),
        ));
    }
    if decision != "approve_class" && standing_rule.is_some() {
        return Some(decision_error_payload(
            "invalid_standing_rule",
            "a standing rule is only valid with approve_class; one-time decisions never persist",
        ));
    }
    if decision == "approve_class" {
        let Some(rule) = standing_rule else {
            return Some(decision_error_payload(
                "invalid_standing_rule",
                "approve_class requires an explicit scope from the permission dialog",
            ));
        };
        if !standing_rule_is_valid(rule) {
            return Some(decision_error_payload(
                "invalid_standing_rule",
                "the standing rule needs an action class, non-empty scope, expiry and positive max uses",
            ));
        }
    }
    None
}

fn standing_rule_is_valid(rule: &Value) -> bool {
    let non_empty = |key: &str| {
        rule.get(key)
            .and_then(Value::as_str)
            .is_some_and(|value| !value.trim().is_empty())
    };
    non_empty("action_class")
        && non_empty("scope_kind")
        && non_empty("scope_value")
        && non_empty("expires_at")
        && rule
            .get("max_uses")
            .and_then(Value::as_u64)
            .is_some_and(|uses| u32::try_from(uses).is_ok_and(|uses| uses > 0))
}

fn decision_body(decision: &str, standing_rule: Option<&Value>) -> Value {
    let mut body = json!({ "decision": decision });
    if let Some(rule) = standing_rule
        && let Some(map) = body.as_object_mut()
    {
        map.insert("standing_rule".to_string(), rule.clone());
    }
    body
}

fn practice_decision(
    state: &AppState,
    approval_id: &str,
    decision: &str,
    standing_rule: Option<&Value>,
) -> Value {
    let session = match state.practice.lock() {
        Ok(slot) => slot,
        Err(error) => {
            return json!({
                "ok": false,
                "error": {
                    "status": 503,
                    "code": "practice_unavailable",
                    "message": format!("the practice slot is unavailable: {error}"),
                    "retryable": false,
                    "details": Value::Null,
                }
            });
        }
    };
    let Some(session) = session.as_ref() else {
        return json!({
            "ok": false,
            "error": {
                "status": 404,
                "code": "practice_not_found",
                "message": "There is no active practice approval.",
                "retryable": false,
                "details": Value::Null,
            }
        });
    };
    let path = format!("/v1/approvals/{approval_id}/decision");
    let body = decision_body(decision, standing_rule);
    match session
        .client()
        .request_problem("POST", &path, Some(&body), DECISION_TIMEOUT)
    {
        Ok(approval) => {
            let _ = crate::setup::update_marker(
                &state.app_data,
                json!({ "practice_decision": decision }),
            );
            json!({ "ok": true, "approval": approval })
        }
        Err(problem) => json!({ "ok": false, "error": problem.to_json() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> Value {
        json!({
            "action_class": "write",
            "scope_kind": "path",
            "scope_value": "notes.txt",
            "expires_at": "2027-01-04T00:00:00.000Z",
            "max_uses": 100
        })
    }

    #[test]
    fn approve_class_requires_a_complete_non_empty_scope() {
        assert!(decision_error("approve_class", None).is_some());
        assert!(decision_error("approve_class", Some(&json!(null))).is_some());
        let mut empty_scope = rule();
        empty_scope["scope_value"] = json!("  ");
        assert!(decision_error("approve_class", Some(&empty_scope)).is_some());
        let mut missing_class = rule();
        missing_class
            .as_object_mut()
            .expect("object")
            .remove("action_class");
        assert!(decision_error("approve_class", Some(&missing_class)).is_some());
        let mut zero_uses = rule();
        zero_uses["max_uses"] = json!(0);
        assert!(decision_error("approve_class", Some(&zero_uses)).is_some());
        assert!(decision_error("approve_class", Some(&rule())).is_none());
    }

    #[test]
    fn one_time_decisions_reject_a_standing_rule() {
        assert!(decision_error("approve_once", Some(&rule())).is_some());
        assert!(decision_error("deny", Some(&rule())).is_some());
        assert!(decision_error("approve_once", None).is_none());
        assert!(decision_error("deny", None).is_none());
        assert!(decision_error("allow_run", None).is_none());
        assert!(decision_error("allow_run", Some(&rule())).is_some());
    }
}
