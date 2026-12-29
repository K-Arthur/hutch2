mod batching;
mod card;
mod compact;
mod consequence;
mod cost;
mod private_approval_card;
mod recommend;
mod records;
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
    state: State<'_, AppState>,
) -> Value {
    if !matches!(
        decision.as_str(),
        "approve_once" | "approve_class" | "allow_run" | "deny"
    ) {
        return json!({
            "ok": false,
            "error": {
                "status": 400,
                "code": "invalid_decision",
                "message": format!("unknown approval decision {decision}"),
                "retryable": false,
                "details": Value::Null,
            }
        });
    }
    if practice.unwrap_or(false) {
        return practice_decision(&state, &approval_id, &decision);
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
    let body = json!({ "decision": decision });
    match client.request_problem("POST", &path, Some(&body), DECISION_TIMEOUT) {
        Ok(approval) => json!({ "ok": true, "approval": approval }),
        Err(problem) => json!({ "ok": false, "error": problem.to_json() }),
    }
}

fn practice_decision(state: &AppState, approval_id: &str, decision: &str) -> Value {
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
    match session.client().request_problem(
        "POST",
        &path,
        Some(&json!({ "decision": decision })),
        DECISION_TIMEOUT,
    ) {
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
