//! Progressive throttling keyed by normalized email hash (and, behind a
//! trusted proxy, client address hash). Unknown addresses are tracked the same
//! way as registered ones so lockout timing does not reveal whether an account
//! exists. State is persisted in the shared accounts store and bounded.

use crate::auth::model::{AuthStore, LoginAttempt};
use crate::http::Request;

const PRUNE_AFTER_SECONDS: u64 = 24 * 60 * 60;
const MAX_TRACKED: usize = 10_000;

pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

pub fn throttle_key(email: &str) -> String {
    crate::store::sha256_hex(normalize_email(email).as_bytes())
}

/// Namespace a one-time-token or MFA key so independent flows do not clear
/// each other's failure counters.
pub fn scoped_key(scope: &str, value: &str) -> String {
    format!("{scope}:{}", crate::store::sha256_hex(value.as_bytes()))
}

/// Client address key for distributed login throttling. Forwarded headers are
/// only consulted when the operator explicitly marks the service as running
/// behind a trusted proxy; otherwise every loopback caller shares no IP key.
pub fn client_key(request: &Request, trusted_proxy: bool) -> Option<String> {
    if !trusted_proxy {
        return None;
    }
    let value = request.header("x-forwarded-for")?;
    let candidate = value
        .split(',')
        .map(str::trim)
        .rfind(|part| !part.is_empty())?;
    if candidate.is_empty()
        || candidate.len() > 64
        || candidate
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    Some(scoped_key("ip", candidate))
}

pub fn lock_remaining(auth: &AuthStore, key: &str, now: u64) -> u64 {
    auth.login_attempts
        .get(key)
        .map(|attempt| attempt.locked_until.saturating_sub(now))
        .unwrap_or(0)
}

pub fn record_failure(auth: &mut AuthStore, key: &str, now: u64) -> u64 {
    prune(auth, now);
    let attempt = auth
        .login_attempts
        .entry(key.to_string())
        .or_insert(LoginAttempt {
            failures: 0,
            first_failure_at: now,
            last_failure_at: now,
            locked_until: 0,
        });
    if now.saturating_sub(attempt.first_failure_at) > PRUNE_AFTER_SECONDS {
        attempt.failures = 0;
        attempt.first_failure_at = now;
    }
    attempt.failures = attempt.failures.saturating_add(1);
    attempt.last_failure_at = now;
    attempt.locked_until = now.saturating_add(lock_seconds(attempt.failures));
    attempt.locked_until
}

pub fn clear_failures(auth: &mut AuthStore, key: &str) {
    auth.login_attempts.remove(key);
}

pub fn lock_seconds(failures: u32) -> u64 {
    match failures {
        0..=4 => 0,
        5..=7 => 30,
        8..=10 => 300,
        11..=14 => 900,
        _ => 3600,
    }
}

/// Drop stale entries and cap the map so unauthenticated probing cannot grow
/// the accounts file without bound.
fn prune(auth: &mut AuthStore, now: u64) {
    auth.login_attempts
        .retain(|_, attempt| now.saturating_sub(attempt.last_failure_at) <= PRUNE_AFTER_SECONDS);
    if auth.login_attempts.len() < MAX_TRACKED {
        return;
    }
    let mut ordered: Vec<(String, u64)> = auth
        .login_attempts
        .iter()
        .map(|(key, attempt)| (key.clone(), attempt.last_failure_at))
        .collect();
    ordered.sort_by_key(|(_, ts)| std::cmp::Reverse(*ts));
    let keep: std::collections::BTreeSet<String> = ordered
        .into_iter()
        .take(MAX_TRACKED / 2)
        .map(|(key, _)| key)
        .collect();
    auth.login_attempts.retain(|key, _| keep.contains(key));
}
