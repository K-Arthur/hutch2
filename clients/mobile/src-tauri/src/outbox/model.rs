//! Shared outbox types and payload validation.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_PROMPT_CHARS: usize = 8000;

/// One in-app decision intent before an idempotency key is attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionIntent {
    pub approval_id: String,
    pub decision: String,
    pub standing_action_class: Option<String>,
    pub standing_scope_kind: Option<String>,
    pub standing_scope_value: Option<String>,
    pub standing_expires_at: Option<String>,
    pub standing_max_uses: Option<u32>,
}

/// Payload stored in one durable outbox entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutboxPayload {
    Decision {
        approval_id: String,
        decision: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        standing_action_class: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        standing_scope_kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        standing_scope_value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        standing_expires_at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        standing_max_uses: Option<u32>,
    },
    Send {
        bot_id: String,
        prompt: String,
    },
    Cancel {
        run_id: String,
    },
}

/// One pending outbox entry with its stable key and submission sequence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxItem {
    pub seq: u64,
    pub idempotency_key: String,
    pub created_at_ms: u64,
    pub payload: OutboxPayload,
}

/// Local record of a decision the daemon has already answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsweredDecision {
    pub decision: String,
    pub outcome: String,
    pub answered_at_ms: u64,
}

/// Result of putting one item on disk.
#[derive(Debug)]
pub enum EnqueueOutcome {
    Queued(OutboxItem),
    AlreadyPending(OutboxItem),
    AlreadyAnswered(AnsweredDecision),
}

/// Transport result for one delivery attempt.
#[derive(Debug)]
pub enum SendResult {
    Delivered(Value),
    Refused {
        status: u16,
        code: String,
        message: String,
    },
    Retry {
        reason: String,
    },
}

/// One item that was actually attempted during a flush.
#[derive(Debug)]
pub struct ItemResult {
    pub seq: u64,
    pub idempotency_key: String,
    pub outcome: SendResult,
}

/// Summary of one ordered flush pass.
#[derive(Debug)]
pub struct FlushReport {
    pub results: Vec<ItemResult>,
    pub pending: usize,
    pub stopped: bool,
}

/// Outcome returned to a Tauri command that submitted one item.
#[derive(Debug)]
pub enum SubmitResult {
    Delivered {
        seq: u64,
        body: Value,
    },
    Refused {
        seq: u64,
        status: u16,
        code: String,
        message: String,
    },
    Queued {
        seq: u64,
        pending: usize,
        reason: String,
    },
    AlreadyAnswered(AnsweredDecision),
}

/// Convert one validated intent into its stored payload.
pub(crate) fn decision_payload(intent: DecisionIntent) -> OutboxPayload {
    OutboxPayload::Decision {
        approval_id: intent.approval_id,
        decision: intent.decision,
        standing_action_class: intent.standing_action_class,
        standing_scope_kind: intent.standing_scope_kind,
        standing_scope_value: intent.standing_scope_value,
        standing_expires_at: intent.standing_expires_at,
        standing_max_uses: intent.standing_max_uses,
    }
}

/// Approval id a payload decides, when it is a decision.
pub(crate) fn decision_approval_id(payload: &OutboxPayload) -> Option<&str> {
    match payload {
        OutboxPayload::Decision { approval_id, .. } => Some(approval_id),
        _ => None,
    }
}

/// Whether an HTTP status should keep the item pending and stop the queue.
pub fn retryable_status(status: u16) -> bool {
    status == 0 || status == 408 || status == 429 || status >= 500
}

pub(crate) fn daemon_client_key(payload: &OutboxPayload) -> String {
    let prefix = match payload {
        OutboxPayload::Decision { .. } => "mobile-decision",
        OutboxPayload::Send { .. } => "mobile-send",
        OutboxPayload::Cancel { .. } => "mobile-cancel",
    };
    crate::daemon_client::new_idempotency_key(prefix)
}

pub(crate) fn validate_item(item: &OutboxItem) -> Result<(), String> {
    if item.seq == 0 {
        return Err("outbox item sequence is malformed".to_string());
    }
    if !valid_key(&item.idempotency_key) {
        return Err("outbox idempotency key is malformed".to_string());
    }
    validate_payload(&item.payload)
}

pub(crate) fn validate_payload(payload: &OutboxPayload) -> Result<(), String> {
    match payload {
        OutboxPayload::Decision {
            approval_id,
            decision,
            standing_action_class,
            standing_scope_kind,
            standing_scope_value,
            standing_expires_at,
            ..
        } => validate_decision_fields(
            approval_id,
            decision,
            [
                standing_action_class.as_ref(),
                standing_scope_kind.as_ref(),
                standing_scope_value.as_ref(),
                standing_expires_at.as_ref(),
            ],
        ),
        OutboxPayload::Send { bot_id, prompt } => validate_send_fields(bot_id, prompt),
        OutboxPayload::Cancel { run_id } => validate_run_id(run_id),
    }
}

fn validate_decision_fields(
    approval_id: &str,
    decision: &str,
    standing: [Option<&String>; 4],
) -> Result<(), String> {
    if !valid_identifier(approval_id, 128) {
        return Err("the approval id is malformed".to_string());
    }
    if !matches!(decision, "approve_once" | "approve_class" | "deny") {
        return Err("the decision is malformed".to_string());
    }
    for text in standing.into_iter().flatten() {
        if text.is_empty() || text.len() > 80 || text.chars().any(char::is_control) {
            return Err("the standing rule field is malformed".to_string());
        }
    }
    Ok(())
}

fn validate_send_fields(bot_id: &str, prompt: &str) -> Result<(), String> {
    if !valid_identifier(bot_id, 80) {
        return Err("the bot id is malformed".to_string());
    }
    let trimmed = prompt.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_PROMPT_CHARS || trimmed.contains('\0') {
        return Err("the message is malformed".to_string());
    }
    Ok(())
}

fn validate_run_id(run_id: &str) -> Result<(), String> {
    if valid_identifier(run_id, 128) {
        Ok(())
    } else {
        Err("the run id is malformed".to_string())
    }
}

fn valid_identifier(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_key(value: &str) -> bool {
    (8..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
