//! Durable on-phone outbox for approval decisions and shell commands.
//!
//! Every decision and command is written to `<app data>/mobile/outbox.json`
//! (atomic temp-file rename plus fsync) before any network call. Pending items
//! are delivered in submission order with a stable `Idempotency-Key` generated
//! at enqueue time, so an app kill or lost response retries the same key
//! instead of applying twice. Decisions additionally keep an answered set that
//! refuses a second enqueue after the daemon has answered. The outbox only
//! stores and forwards signed intents: `DecisionClient` still signs the
//! canonical S3.2 message with the device key at send time.

use std::fs;
use std::path::Path;

use serde_json::Value;

pub mod dispatch;
mod model;
mod store;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

pub use model::{
    AnsweredDecision, DecisionIntent, EnqueueOutcome, FlushReport, ItemResult, OutboxItem,
    OutboxPayload, SendResult, SubmitResult, retryable_status,
};
pub use store::store_path;

use model::{
    daemon_client_key, decision_approval_id, decision_payload, now_ms, validate_item,
    validate_payload,
};
use store::OutboxFile;

/// Put one decision intent on disk without any send attempt.
pub fn enqueue_decision(app_data: &Path, intent: DecisionIntent) -> Result<EnqueueOutcome, String> {
    let _guard = store::lock()?;
    let mut file = store::load(app_data)?;
    enqueue_decision_locked(app_data, &mut file, intent)
}

/// Put one command on disk without any send attempt.
pub fn enqueue_command(app_data: &Path, payload: OutboxPayload) -> Result<OutboxItem, String> {
    let _guard = store::lock()?;
    let mut file = store::load(app_data)?;
    append_item(app_data, &mut file, payload)
}

/// Flush pending items in submission order against the supplied transport.
pub fn flush(
    app_data: &Path,
    transport: &mut dyn FnMut(&OutboxItem) -> SendResult,
) -> Result<FlushReport, String> {
    let _guard = store::lock()?;
    let mut file = store::load(app_data)?;
    flush_locked(app_data, &mut file, transport)
}

/// Persist one decision before attempting delivery, then flush the queue.
pub fn submit_decision(
    app_data: &Path,
    intent: DecisionIntent,
    transport: &mut dyn FnMut(&OutboxItem) -> SendResult,
) -> Result<SubmitResult, String> {
    let _guard = store::lock()?;
    let mut file = store::load(app_data)?;
    let payload = decision_payload(intent.clone());
    validate_payload(&payload)?;
    let seq = match enqueue_decision_locked(app_data, &mut file, intent)? {
        EnqueueOutcome::Queued(item) | EnqueueOutcome::AlreadyPending(item) => item.seq,
        EnqueueOutcome::AlreadyAnswered(answer) => {
            return Ok(SubmitResult::AlreadyAnswered(answer));
        }
    };
    submit_existing(app_data, &mut file, seq, transport)
}

/// Persist one command before attempting delivery, then flush the queue.
pub fn submit_command(
    app_data: &Path,
    payload: OutboxPayload,
    transport: &mut dyn FnMut(&OutboxItem) -> SendResult,
) -> Result<SubmitResult, String> {
    if matches!(payload, OutboxPayload::Decision { .. }) {
        return Err("the decision payload must use submit_decision".to_string());
    }
    let _guard = store::lock()?;
    let mut file = store::load(app_data)?;
    let item = append_item(app_data, &mut file, payload)?;
    submit_existing(app_data, &mut file, item.seq, transport)
}

/// Number of items still waiting to be delivered.
pub fn pending_count(app_data: &Path) -> Result<usize, String> {
    Ok(store::load(app_data)?.pending.len())
}

/// Remove the outbox file; used when this phone is unpaired.
pub fn clear(app_data: &Path) -> Result<(), String> {
    let _guard = store::lock()?;
    match fs::remove_file(store_path(app_data)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot clear the outbox: {error}")),
    }
}

fn submit_existing(
    app_data: &Path,
    file: &mut OutboxFile,
    seq: u64,
    transport: &mut dyn FnMut(&OutboxItem) -> SendResult,
) -> Result<SubmitResult, String> {
    let report = flush_locked(app_data, file, transport)?;
    let found = report.results.into_iter().find(|result| result.seq == seq);
    Ok(match found {
        Some(ItemResult {
            outcome: SendResult::Delivered(body),
            ..
        }) => SubmitResult::Delivered { seq, body },
        Some(ItemResult {
            outcome:
                SendResult::Refused {
                    status,
                    code,
                    message,
                },
            ..
        }) => SubmitResult::Refused {
            seq,
            status,
            code,
            message,
        },
        Some(ItemResult {
            outcome: SendResult::Retry { reason },
            ..
        }) => SubmitResult::Queued {
            seq,
            pending: report.pending,
            reason,
        },
        None => SubmitResult::Queued {
            seq,
            pending: report.pending,
            reason: "an earlier outbox item is waiting to send".to_string(),
        },
    })
}

fn enqueue_decision_locked(
    app_data: &Path,
    file: &mut OutboxFile,
    intent: DecisionIntent,
) -> Result<EnqueueOutcome, String> {
    let payload = decision_payload(intent);
    validate_payload(&payload)?;
    let Some(approval_id) = decision_approval_id(&payload).map(str::to_string) else {
        return Err("the decision payload is malformed".to_string());
    };
    if let Some(answer) = file.answered.get(&approval_id) {
        return Ok(EnqueueOutcome::AlreadyAnswered(answer.clone()));
    }
    let existing = file
        .pending
        .iter()
        .find(|item| decision_approval_id(&item.payload) == Some(approval_id.as_str()))
        .cloned();
    if let Some(existing) = existing {
        let same_decision = match (&existing.payload, &payload) {
            (
                OutboxPayload::Decision {
                    decision: first, ..
                },
                OutboxPayload::Decision {
                    decision: second, ..
                },
            ) => first == second,
            _ => false,
        };
        if !same_decision {
            return Err(
                "decision_replayed:a different decision for this approval is already waiting"
                    .to_string(),
            );
        }
        return Ok(EnqueueOutcome::AlreadyPending(existing));
    }
    Ok(EnqueueOutcome::Queued(append_item(
        app_data, file, payload,
    )?))
}

fn append_item(
    app_data: &Path,
    file: &mut OutboxFile,
    payload: OutboxPayload,
) -> Result<OutboxItem, String> {
    validate_payload(&payload)?;
    file.version = store::VERSION;
    file.next_seq = file.next_seq.saturating_add(1).max(1);
    let item = OutboxItem {
        seq: file.next_seq,
        idempotency_key: daemon_client_key(&payload),
        created_at_ms: now_ms(),
        payload,
    };
    validate_item(&item)?;
    file.pending.push(item.clone());
    store::save(app_data, file)?;
    Ok(item)
}

fn flush_locked(
    app_data: &Path,
    file: &mut OutboxFile,
    transport: &mut dyn FnMut(&OutboxItem) -> SendResult,
) -> Result<FlushReport, String> {
    let mut results = Vec::new();
    let mut stopped = false;
    while !file.pending.is_empty() {
        let item = file.pending[0].clone();
        let outcome = transport(&item);
        let answer = match &outcome {
            SendResult::Delivered(_) => Some("delivered".to_string()),
            SendResult::Refused { code, .. } => Some(format!("refused:{code}")),
            SendResult::Retry { .. } => None,
        };
        let Some(answer) = answer else {
            results.push(ItemResult {
                seq: item.seq,
                idempotency_key: item.idempotency_key,
                outcome,
            });
            stopped = true;
            break;
        };
        record_answer(file, &item, answer)?;
        file.pending.remove(0);
        store::save(app_data, file)?;
        results.push(ItemResult {
            seq: item.seq,
            idempotency_key: item.idempotency_key,
            outcome,
        });
    }
    Ok(FlushReport {
        results,
        pending: file.pending.len(),
        stopped,
    })
}

fn record_answer(file: &mut OutboxFile, item: &OutboxItem, outcome: String) -> Result<(), String> {
    let OutboxPayload::Decision {
        approval_id,
        decision,
        ..
    } = &item.payload
    else {
        return Ok(());
    };
    file.answered.insert(
        approval_id.clone(),
        AnsweredDecision {
            decision: decision.clone(),
            outcome,
            answered_at_ms: now_ms(),
        },
    );
    Ok(())
}

/// Convert a command result into the JSON shape the shell returns.
pub fn command_result(result: SubmitResult) -> Result<Value, String> {
    match result {
        SubmitResult::Delivered { body, .. } => Ok(body),
        SubmitResult::Refused { code, message, .. } => Err(format!("{code}:{message}")),
        SubmitResult::Queued { pending, .. } => Ok(serde_json::json!({
            "queued": true,
            "state": "queued",
            "pending": pending,
        })),
        SubmitResult::AlreadyAnswered(_) => Err(
            "decision_replayed:this decision was already sent; Hutch did not apply it twice"
                .to_string(),
        ),
    }
}
