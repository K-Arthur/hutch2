mod batching;
mod card;
mod consequence;
mod cost;
mod recommend;
mod records;
mod regret;
mod settings;
mod view;
mod what;
mod why;

use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::commands_run::client_wait;

const DECISION_TIMEOUT: Duration = Duration::from_secs(10);

#[tauri::command]
pub fn approvals_view(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))?;
    view::build_view(&client, &state.app_data)
}

#[tauri::command]
pub fn set_approval_settings(
    batch_low_risk: bool,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    settings::save(&state.app_data, settings::Settings { batch_low_risk })
}

#[tauri::command]
pub fn approval_decide(approval_id: String, decision: String, state: State<'_, AppState>) -> Value {
    if !matches!(decision.as_str(), "approve_once" | "approve_class" | "deny") {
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
