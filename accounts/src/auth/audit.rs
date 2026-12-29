//! Authentication audit trail persisted in the accounts store. Events record
//! what happened and for which account; they never include passwords, tokens,
//! cookies, reset links or request bodies.

use serde_json::{Value, json};

use crate::auth::model::{AuthAudit, AuthStore};

const MAX_AUDIT_EVENTS: usize = 2_000;

pub fn record(
    auth: &mut AuthStore,
    now: u64,
    event: &str,
    account_id: Option<&str>,
    outcome: &str,
    detail: Option<&str>,
) {
    let detail = detail.map(sanitize);
    auth.audit.push(AuthAudit {
        ts: now,
        event: event.to_string(),
        account_id: account_id.map(str::to_string),
        outcome: outcome.to_string(),
        detail,
    });
    if auth.audit.len() > MAX_AUDIT_EVENTS {
        let excess = auth.audit.len() - MAX_AUDIT_EVENTS;
        auth.audit.drain(0..excess);
    }
}

pub fn recent(auth: &AuthStore, limit: usize) -> Vec<Value> {
    let limit = limit.min(MAX_AUDIT_EVENTS);
    auth.audit
        .iter()
        .rev()
        .take(limit)
        .map(|event| {
            json!({
                "ts": event.ts,
                "event": event.event,
                "account_id": event.account_id,
                "outcome": event.outcome,
                "detail": event.detail,
            })
        })
        .collect()
}

fn sanitize(detail: &str) -> String {
    detail
        .chars()
        .filter(|ch| !ch.is_control())
        .take(120)
        .collect()
}
