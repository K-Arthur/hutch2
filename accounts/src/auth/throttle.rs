//! Progressive sign-in throttling keyed by normalized email hash. Unknown
//! addresses are tracked the same way as registered ones so lockout timing
//! does not reveal whether an account exists. State is persisted in the
//! accounts store and bounded in size.

use crate::auth::model::{AuthStore, LoginAttempt};

const PRUNE_AFTER_SECONDS: u64 = 24 * 60 * 60;
const MAX_TRACKED: usize = 10_000;
const MAX_RETENTION: u64 = 60 * 60;

pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

pub fn throttle_key(email: &str) -> String {
    crate::store::sha256_hex(normalize_email(email).as_bytes())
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
    auth.login_attempts.retain(|_, attempt| {
        now.saturating_sub(attempt.last_failure_at) <= PRUNE_AFTER_SECONDS
            && attempt.locked_until.saturating_sub(now) <= MAX_RETENTION
    });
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
