//! Authentication audit trail persisted in the accounts store. Events record
//! what happened and for which account; they never include passwords, tokens,
//! cookies, reset links, recovery codes or request bodies.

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

pub fn recent_for(auth: &AuthStore, account_id: &str, limit: usize) -> Vec<AuthAudit> {
    let limit = limit.min(MAX_AUDIT_EVENTS);
    auth.audit
        .iter()
        .rev()
        .filter(|event| event.account_id.as_deref() == Some(account_id))
        .take(limit)
        .cloned()
        .collect()
}

fn sanitize(detail: &str) -> String {
    detail
        .chars()
        .filter(|ch| !ch.is_control())
        .take(120)
        .collect()
}
