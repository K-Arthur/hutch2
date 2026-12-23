//! Desktop-side calls for the S4.2 relay surface (Desktop 19 and 19b).
//! The desktop consumes entitlement from the daemon; it never sells and never
//! holds a Stripe key or card data.

use std::time::Duration;

use serde_json::Value;
use tauri::State;

use crate::AppState;
use crate::commands_run::client_wait;

const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(8);

#[tauri::command(async)]
pub fn account_view(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_wait(&state, ACCOUNT_TIMEOUT)?;
    client.get("/v1/account", ACCOUNT_TIMEOUT)
}

#[tauri::command(async)]
pub fn account_refresh(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_wait(&state, ACCOUNT_TIMEOUT)?;
    client.post(
        "/v1/account/refresh",
        Some(&serde_json::json!({})),
        ACCOUNT_TIMEOUT,
    )
}
