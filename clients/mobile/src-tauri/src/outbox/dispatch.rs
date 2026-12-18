//! Production delivery for outbox items and the reconnect worker.
//!
//! Decisions still go through the shipped `hutch-push` native signer; the
//! outbox only supplies the stable idempotency key it persisted. Commands use
//! the existing C1 loopback API with that same stable key.

use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::AppHandle;

use super::{OutboxItem, OutboxPayload, SendResult, retryable_status};
use crate::c1::ApiError;
use crate::shell;

const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Deliver one item and classify the result for the outbox queue.
pub(crate) fn send_item(app: &AppHandle, ctx: &shell::Context, item: &OutboxItem) -> SendResult {
    match &item.payload {
        OutboxPayload::Decision {
            approval_id,
            decision,
            standing_action_class,
            standing_scope_kind,
            standing_scope_value,
            standing_expires_at,
            standing_max_uses,
        } => send_decision(
            app,
            ctx,
            item,
            DecisionFields {
                approval_id,
                decision,
                standing_action_class: standing_action_class.as_deref(),
                standing_scope_kind: standing_scope_kind.as_deref(),
                standing_scope_value: standing_scope_value.as_deref(),
                standing_expires_at: standing_expires_at.as_deref(),
                standing_max_uses: *standing_max_uses,
            },
        ),
        OutboxPayload::Send { bot_id, prompt } => {
            match ctx
                .api
                .send_message_keyed(bot_id, prompt, &item.idempotency_key)
            {
                Ok(body) => SendResult::Delivered(body),
                Err(error) => classify_api_error(error),
            }
        }
        OutboxPayload::Cancel { run_id } => {
            match ctx.api.cancel_keyed(run_id, &item.idempotency_key) {
                Ok(body) => SendResult::Delivered(body),
                Err(error) => classify_api_error(error),
            }
        }
    }
}

struct DecisionFields<'a> {
    approval_id: &'a str,
    decision: &'a str,
    standing_action_class: Option<&'a str>,
    standing_scope_kind: Option<&'a str>,
    standing_scope_value: Option<&'a str>,
    standing_expires_at: Option<&'a str>,
    standing_max_uses: Option<u32>,
}

fn send_decision(
    app: &AppHandle,
    ctx: &shell::Context,
    item: &OutboxItem,
    fields: DecisionFields<'_>,
) -> SendResult {
    let request = hutch_push::DecideRequest {
        base_url: ctx.paired.base_url.clone(),
        channel_token: ctx.token.clone(),
        approval_id: fields.approval_id.to_string(),
        decision: fields.decision.to_string(),
        idempotency_key: item.idempotency_key.clone(),
        standing_action_class: fields.standing_action_class.map(str::to_string),
        standing_scope_kind: fields.standing_scope_kind.map(str::to_string),
        standing_scope_value: fields.standing_scope_value.map(str::to_string),
        standing_expires_at: fields.standing_expires_at.map(str::to_string),
        standing_max_uses: fields.standing_max_uses,
    };
    let response = match hutch_push::decide_signed(app, request) {
        Ok(response) => response,
        Err(error) => {
            return SendResult::Retry {
                reason: format!("decision_bridge_unavailable:{}", clean(&error)),
            };
        }
    };
    let status = u16::try_from(response.status).unwrap_or(0);
    if status == 0 {
        return SendResult::Retry {
            reason: format!(
                "unreachable:{}",
                fallback(&clean(&response.body), "Your computer is unreachable.")
            ),
        };
    }
    let body: Value = serde_json::from_str(&response.body)
        .unwrap_or_else(|_| json!({"message": clean(&response.body)}));
    if (200..300).contains(&status) {
        return SendResult::Delivered(body);
    }
    let code = body
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("approval_decision_failed");
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("the daemon refused the decision");
    if retryable_status(status) {
        SendResult::Retry {
            reason: format!("{code}:{}", clean(message)),
        }
    } else {
        SendResult::Refused {
            status,
            code: code.to_string(),
            message: clean(message),
        }
    }
}

fn classify_api_error(error: ApiError) -> SendResult {
    match error {
        ApiError::Unreachable(detail) => SendResult::Retry {
            reason: format!("unreachable:{}", clean(&detail)),
        },
        ApiError::Problem {
            status,
            code,
            message,
        } => {
            if retryable_status(status) {
                SendResult::Retry {
                    reason: format!("{code}:{}", clean(&message)),
                }
            } else {
                SendResult::Refused {
                    status,
                    code,
                    message: clean(&message),
                }
            }
        }
    }
}

fn clean(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fallback(value: &str, default: &str) -> String {
    if value.is_empty() {
        default.to_string()
    } else {
        value.to_string()
    }
}

/// Start the background worker that drains pending items when the daemon is back.
pub fn start(app: AppHandle) {
    let spawned = thread::Builder::new()
        .name("hutch-outbox".to_string())
        .spawn(move || {
            loop {
                thread::sleep(POLL_INTERVAL);
                tick(&app);
            }
        });
    if let Err(error) = spawned {
        eprintln!("hutch outbox: cannot start worker: {error}");
    }
}

fn tick(app: &AppHandle) {
    let Ok(ctx) = shell::context(app) else {
        return;
    };
    let Ok(app_data) = crate::session::app_data_dir(app) else {
        return;
    };
    match super::pending_count(&app_data) {
        Ok(0) => {}
        Ok(_) => {
            if let Err(error) = super::flush(&app_data, &mut |item| send_item(app, &ctx, item)) {
                eprintln!("hutch outbox: flush failed: {error}");
            }
        }
        Err(error) => eprintln!("hutch outbox: cannot read pending count: {error}"),
    }
    if let Err(error) = hutch_push::flush_decision_outbox(app)
        && !error.contains("unavailable")
    {
        eprintln!("hutch outbox: native outbox flush failed: {error}");
    }
}
