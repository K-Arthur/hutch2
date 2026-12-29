//! In-app approval flow commands for the S3.5 mobile shell.
//!
//! The phone fetches the daemon's approval record, renders the daemon's own
//! options, asks the platform confirmation gate before a decision leaves the
//! phone, and submits the signed decision intent through the durable outbox.
//! Refusals keep the daemon's named code so the webview maps them to plain
//! language. Private runs never enter the in-app decision path.

use std::path::Path;

use serde_json::{Value, json};
use tauri::AppHandle;

use crate::c1::ApiError;
use crate::outbox::{self, DecisionIntent, SubmitResult};
use crate::session;
use crate::shell;

use support::{
    base64_encode, clean_detail, confirmation_prompt_text, fallback, is_private_approval,
    private_id, private_refusal, standing_expires_at, text_at, validate_approval_id,
    validate_decision,
};

mod cache;
mod support;
#[cfg(test)]
mod tests;

const CONFIRM_TITLE: &str = "Confirm it's you";
const PRACTICE_SUMMARY: &str = "Call the venue on Monday at 10:00";
const APPROVE_CLASS: &str = "approve_class";
const STANDING_MAX_USES: u32 = 100;

/// Fetch one approval record for the in-app sheet and cache the public record.
/// When the computer is unreachable, the last cached public record is used so
/// a decision can still be queued offline.
#[tauri::command]
pub fn get_approval(app: AppHandle, approval_id: String) -> Result<Value, String> {
    validate_approval_id(&approval_id)?;
    if private_id(&approval_id) {
        return Err(private_refusal());
    }
    let ctx = shell::context(&app)?;
    let app_data = session::app_data_dir(&app)?;
    let approval = match ctx.api.approval(&approval_id) {
        Ok(value) => {
            if is_private_approval(&value) {
                return Err(private_refusal());
            }
            cache::save(&app_data, &value)?;
            value
        }
        Err(ApiError::Unreachable(detail)) => cache::load(&app_data, &approval_id)
            .map_err(|error| format!("unavailable:{error}"))?
            .ok_or_else(|| ApiError::Unreachable(detail).into_command_string())?,
        Err(error) => return Err(error.into_command_string()),
    };
    if is_private_approval(&approval) {
        return Err(private_refusal());
    }
    Ok(approval)
}

/// Fetch a computer approval's redacted picture as a data URI for the sheet.
/// Private approvals never reach this command.
#[tauri::command]
pub fn get_approval_screenshot(app: AppHandle, approval_id: String) -> Result<Value, String> {
    validate_approval_id(&approval_id)?;
    if private_id(&approval_id) {
        return Err(private_refusal());
    }
    let ctx = shell::context(&app)?;
    let bytes = ctx
        .api
        .approval_screenshot(&approval_id)
        .map_err(ApiError::into_command_string)?;
    Ok(json!({
        "mime": "image/png",
        "data_uri": format!("data:image/png;base64,{}", base64_encode(&bytes)),
    }))
}

/// Fetch, confirm when needed and submit one signed in-app decision.
#[tauri::command]
pub fn decide_in_app(
    app: AppHandle,
    approval_id: String,
    decision: String,
    confirm_mode: Option<String>,
) -> Result<Value, String> {
    let mode = confirm_mode.as_deref().unwrap_or("every");
    decide_in_app_mode(&app, &approval_id, &decision, mode)
}

/// Shared in-app decision path used by the retired proof command too.
pub fn decide_in_app_mode(
    app: &AppHandle,
    approval_id: &str,
    decision: &str,
    confirm_mode: &str,
) -> Result<Value, String> {
    validate_approval_id(approval_id)?;
    validate_decision(decision)?;
    let ctx = shell::context(app)?;
    let app_data = session::app_data_dir(app)?;
    let (approval, remote) = fetch_or_cached(&ctx, &app_data, approval_id)?;
    if is_private_approval(&approval) {
        return Err(private_refusal());
    }
    check_pending_and_offered(&approval, decision)?;
    let action_class = text_at(&approval, "/action/class");
    if !remote || needs_confirmation(confirm_mode, &action_class) {
        confirm_step(app, &approval)?;
    }
    submit_decision(app, &ctx, &app_data, approval_id, decision, &approval)
}

/// Create one proof approval for the paired confirmation practice gate.
#[tauri::command]
pub fn create_practice_approval(app: AppHandle) -> Result<Value, String> {
    let ctx = shell::context(&app)?;
    let approval = ctx
        .api
        .practice_approval(PRACTICE_SUMMARY)
        .map_err(ApiError::into_command_string)?;
    if is_private_approval(&approval) {
        return Err(private_refusal());
    }
    let app_data = session::app_data_dir(&app)?;
    cache::save(&app_data, &approval)?;
    Ok(approval)
}

/// Remove cached approval records when this phone is unpaired.
pub(crate) fn clear_local_cache(app_data: &Path) -> Result<(), String> {
    cache::clear(app_data)
}

/// Collapse whitespace from a daemon or transport message for the shell.
pub(crate) fn clean_message(value: &str) -> String {
    clean_detail(value)
}

/// Consume an approval id handed in by a notification body tap.
#[tauri::command]
pub fn take_pending_approval(app: AppHandle) -> Result<Value, String> {
    let response = hutch_push::take_pending_approval(&app)?;
    match response.approval_id {
        Some(id) if validate_approval_id(&id).is_ok() => Ok(json!({"approvalId": id})),
        _ => Ok(json!({})),
    }
}

fn fetch_or_cached(
    ctx: &shell::Context,
    app_data: &Path,
    approval_id: &str,
) -> Result<(Value, bool), String> {
    match ctx.api.approval(approval_id) {
        Ok(value) => {
            if !is_private_approval(&value) {
                cache::save(app_data, &value)?;
            }
            Ok((value, true))
        }
        Err(ApiError::Unreachable(detail)) => {
            let cached = cache::load(app_data, approval_id)
                .map_err(|error| format!("unavailable:{error}"))?
                .ok_or_else(|| ApiError::Unreachable(detail).into_command_string())?;
            Ok((cached, false))
        }
        Err(error) => Err(error.into_command_string()),
    }
}

fn submit_decision(
    app: &AppHandle,
    ctx: &shell::Context,
    app_data: &Path,
    approval_id: &str,
    decision: &str,
    approval: &Value,
) -> Result<Value, String> {
    let intent = decision_intent(approval_id, decision, approval)?;
    let outcome = outbox::submit_decision(app_data, intent, &mut |item| {
        outbox::dispatch::send_item(app, ctx, item)
    })?;
    match outcome {
        SubmitResult::Delivered { body, .. } => Ok(body),
        SubmitResult::Refused { code, message, .. } => {
            Err(format!("{code}:{}", clean_detail(&message)))
        }
        SubmitResult::Queued { pending, .. } => Ok(json!({
            "state": "queued",
            "queued": true,
            "approval_id": approval_id,
            "decision": decision,
            "pending": pending,
        })),
        SubmitResult::AlreadyAnswered(_) => Err(
            "decision_replayed:this decision was already sent; Hutch did not apply it twice"
                .to_string(),
        ),
    }
}

fn decision_intent(
    approval_id: &str,
    decision: &str,
    approval: &Value,
) -> Result<DecisionIntent, String> {
    let mut intent = DecisionIntent {
        approval_id: approval_id.to_string(),
        decision: decision.to_string(),
        standing_action_class: None,
        standing_scope_kind: None,
        standing_scope_value: None,
        standing_expires_at: None,
        standing_max_uses: None,
    };
    if decision != APPROVE_CLASS {
        return Ok(intent);
    }
    let action_class = text_at(approval, "/action/class");
    if action_class.is_empty() {
        return Err("invalid_standing_rule:this approval has no action class".into());
    }
    intent.standing_action_class = Some(action_class.clone());
    intent.standing_scope_kind = Some("action_class".into());
    intent.standing_scope_value = Some(action_class);
    intent.standing_expires_at = Some(standing_expires_at());
    intent.standing_max_uses = Some(STANDING_MAX_USES);
    Ok(intent)
}

fn confirm_step(app: &AppHandle, approval: &Value) -> Result<(), String> {
    let response = hutch_push::confirm_it_is_you(
        app,
        hutch_push::ConfirmRequest {
            title: CONFIRM_TITLE.to_string(),
            description: confirmation_description(approval),
        },
    )
    .map_err(|error| {
        format!(
            "confirmation_unavailable:{}",
            fallback(
                &clean_detail(&error),
                "Confirmation is unavailable on this phone."
            )
        )
    })?;
    if response.confirmed {
        return Ok(());
    }
    let code = response.code.unwrap_or_else(|| "failed".to_string());
    let message = response.message.unwrap_or_default();
    Err(confirm_refusal(&code, &message))
}

fn confirm_refusal(code: &str, message: &str) -> String {
    match code {
        "cancelled" => "confirmation_cancelled:confirmation was cancelled; nothing was sent".into(),
        "failed" => "confirmation_failed:that did not match; nothing was sent".into(),
        "busy" => "confirmation_busy:another confirmation is already open; nothing was sent".into(),
        "no_screen_lock" => format!(
            "confirmation_unavailable:{}",
            fallback(
                message,
                "Set a screen lock on this phone before approving from the app."
            )
        ),
        _ => format!(
            "confirmation_unavailable:{}",
            fallback(
                message,
                "Confirmation is unavailable on this phone; nothing was sent."
            )
        ),
    }
}

fn check_pending_and_offered(approval: &Value, decision: &str) -> Result<(), String> {
    match approval.get("state").and_then(Value::as_str).unwrap_or("") {
        "pending" => {}
        "expired" => {
            return Err("approval_expired:this approval expired; nothing was applied".into());
        }
        "withdrawn" => {
            return Err(
                "approval_withdrawn:this approval was withdrawn; nothing was applied".into(),
            );
        }
        "approved" | "denied" => {
            return Err(
                "approval_already_decided:this approval was already decided; nothing was changed"
                    .into(),
            );
        }
        _ => return Err("approval_not_pending:this approval is no longer waiting".into()),
    }
    let offered = approval
        .get("options")
        .and_then(Value::as_array)
        .is_some_and(|options| {
            options
                .iter()
                .any(|option| option.get("decision").and_then(Value::as_str) == Some(decision))
        });
    if !offered {
        return Err("option_not_offered:that choice is not offered for this approval".into());
    }
    Ok(())
}

fn needs_confirmation(mode: &str, action_class: &str) -> bool {
    if matches!(action_class, "send" | "pay") {
        return true;
    }
    mode != "sending_payments"
}

fn confirmation_description(approval: &Value) -> String {
    let summary = text_at(approval, "/summary");
    let command = text_at(approval, "/command");
    let target = text_at(approval, "/target/value");
    let tool = text_at(approval, "/action/tool");
    let base = if !summary.trim().is_empty() {
        summary
    } else if !command.trim().is_empty() {
        command
    } else if !target.trim().is_empty() {
        target
    } else if !tool.trim().is_empty() {
        format!("Use {tool}")
    } else {
        "Approve this step".to_string()
    };
    confirmation_prompt_text(&base)
}
