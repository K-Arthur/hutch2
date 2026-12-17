//! In-app approval flow commands for the S3.5 mobile shell.
//!
//! The phone fetches the daemon's approval record, renders the daemon's own
//! options, asks the platform confirmation gate before a decision leaves the
//! phone, and sends the signed decision through the shipped hutch-push bridge.
//! Refusals keep the daemon's named code so the webview maps them to plain
//! language. Private runs never enter the in-app decision path.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tauri::AppHandle;

use crate::c1::ApiError;
use crate::shell;

const CONFIRM_TITLE: &str = "Confirm it's you";
const PRACTICE_SUMMARY: &str = "Call the venue on Monday at 10:00";
const APPROVE_CLASS: &str = "approve_class";
const STANDING_DAYS_SECONDS: u64 = 7 * 24 * 3600;
const STANDING_MAX_USES: u32 = 100;
const MAX_PROMPT_CHARS: usize = 120;

/// Fetch one approval record for the in-app sheet.
#[tauri::command]
pub fn get_approval(app: AppHandle, approval_id: String) -> Result<Value, String> {
    validate_approval_id(&approval_id)?;
    if private_id(&approval_id) {
        return Err(private_refusal());
    }
    let ctx = shell::context(&app)?;
    let approval = ctx
        .api
        .approval(&approval_id)
        .map_err(ApiError::into_command_string)?;
    if is_private_approval(&approval) {
        return Err(private_refusal());
    }
    Ok(approval)
}

/// Fetch, confirm when needed and send one signed in-app decision.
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
    let approval = ctx
        .api
        .approval(approval_id)
        .map_err(ApiError::into_command_string)?;
    if is_private_approval(&approval) {
        return Err(private_refusal());
    }
    check_pending_and_offered(&approval, decision)?;
    let action_class = text_at(&approval, "/action/class");
    if needs_confirmation(confirm_mode, &action_class) {
        confirm_step(app, &approval)?;
    }
    send_signed_decision(app, &ctx, approval_id, decision, &approval)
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
    Ok(approval)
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
    Err(match code.as_str() {
        "cancelled" => "confirmation_cancelled:confirmation was cancelled; nothing was sent".into(),
        "failed" => "confirmation_failed:that did not match; nothing was sent".into(),
        "busy" => "confirmation_busy:another confirmation is already open; nothing was sent".into(),
        "no_screen_lock" => format!(
            "confirmation_unavailable:{}",
            fallback(
                &message,
                "Set a screen lock on this phone before approving from the app."
            )
        ),
        _ => format!(
            "confirmation_unavailable:{}",
            fallback(
                &message,
                "Confirmation is unavailable on this phone; nothing was sent."
            )
        ),
    })
}

fn send_signed_decision(
    app: &AppHandle,
    ctx: &shell::Context,
    approval_id: &str,
    decision: &str,
    approval: &Value,
) -> Result<Value, String> {
    let request = decision_request(ctx, approval_id, decision, approval)?;
    let response = hutch_push::decide_signed(app, request).map_err(|error| {
        format!(
            "decision_bridge_unavailable:{}",
            fallback(
                &clean_detail(&error),
                "The phone's decision path is unavailable."
            )
        )
    })?;
    interpret_decision_response(response)
}

fn decision_request(
    ctx: &shell::Context,
    approval_id: &str,
    decision: &str,
    approval: &Value,
) -> Result<hutch_push::DecideRequest, String> {
    let mut request = hutch_push::DecideRequest {
        base_url: ctx.paired.base_url.clone(),
        channel_token: ctx.token.clone(),
        approval_id: approval_id.to_string(),
        decision: decision.to_string(),
        standing_action_class: None,
        standing_scope_kind: None,
        standing_scope_value: None,
        standing_expires_at: None,
        standing_max_uses: None,
    };
    if decision != APPROVE_CLASS {
        return Ok(request);
    }
    let action_class = text_at(approval, "/action/class");
    if action_class.is_empty() {
        return Err("invalid_standing_rule:this approval has no action class".into());
    }
    request.standing_action_class = Some(action_class.clone());
    request.standing_scope_kind = Some("action_class".into());
    request.standing_scope_value = Some(action_class);
    request.standing_expires_at = Some(standing_expires_at());
    request.standing_max_uses = Some(STANDING_MAX_USES);
    Ok(request)
}

fn interpret_decision_response(response: hutch_push::DecideResponse) -> Result<Value, String> {
    if response.status == 0 {
        return Err(format!(
            "unreachable:{}",
            fallback(
                &clean_detail(&response.body),
                "Your computer is unreachable."
            )
        ));
    }
    let body: Value = serde_json::from_str(&response.body)
        .unwrap_or_else(|_| json!({"message": clean_detail(&response.body)}));
    if (200..300).contains(&response.status) {
        return Ok(body);
    }
    let code = body
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("approval_decision_failed");
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("the daemon refused the decision");
    Err(format!("{code}:{}", clean_detail(message)))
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
    let clean = clean_detail(&base);
    let clipped = truncate_chars(clean.trim_end_matches('.'), MAX_PROMPT_CHARS);
    format!("{clipped}. Use your fingerprint, face or phone PIN.")
}

fn validate_approval_id(value: &str) -> Result<(), String> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if valid {
        Ok(())
    } else {
        Err("invalid_request:the approval id is malformed".into())
    }
}

fn validate_decision(value: &str) -> Result<(), String> {
    if matches!(value, "approve_once" | APPROVE_CLASS | "deny") {
        Ok(())
    } else {
        Err("invalid_decision:that choice is not offered for this approval".into())
    }
}

fn private_id(approval_id: &str) -> bool {
    approval_id.starts_with("private-approval-")
}

fn is_private_approval(approval: &Value) -> bool {
    private_id(text_at(approval, "/id").as_str())
        || text_at(approval, "/run_id").starts_with("private-")
}

fn private_refusal() -> String {
    "private_approval_not_available:private runs stay on your computer".into()
}

fn text_at(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn clean_detail(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fallback(value: &str, default: &str) -> String {
    let clean = clean_detail(value);
    if clean.is_empty() {
        default.to_string()
    } else {
        clean
    }
}

fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut out: String = value.chars().take(max).collect();
    out = out.trim_end().to_string();
    out.push_str("...");
    out
}

fn standing_expires_at() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    format_rfc3339(now.saturating_add(STANDING_DAYS_SECONDS as i64))
}

fn format_rfc3339(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests;
