//! Single-use, time-limited email verification, email-change and password
//! reset tokens. The raw token is sent only in the email link; the store keeps
//! its SHA-256 hash. Consumption is an atomic check-and-set inside the store
//! lock, so a token cannot be replayed even by concurrent requests or by two
//! service processes sharing the store.

use crate::auth::model::{AuthStore, OneTimeToken};
use crate::error::ApiError;

pub const KIND_RESET: &str = "reset";
pub const KIND_VERIFY: &str = "verify";
pub const KIND_CHANGE_EMAIL: &str = "change_email";
pub const RESET_TTL_SECONDS: u64 = 60 * 60;
pub const VERIFY_TTL_SECONDS: u64 = 24 * 60 * 60;
pub const CHANGE_EMAIL_TTL_SECONDS: u64 = 24 * 60 * 60;
const MAX_TOKENS: usize = 2_000;

pub fn issue_token(
    auth: &mut AuthStore,
    kind: &str,
    account_id: &str,
    email: &str,
    pending_email: Option<&str>,
    now: u64,
) -> Result<String, ApiError> {
    let ttl = match kind {
        KIND_RESET => RESET_TTL_SECONDS,
        KIND_VERIFY => VERIFY_TTL_SECONDS,
        KIND_CHANGE_EMAIL => CHANGE_EMAIL_TTL_SECONDS,
        _ => return Err(ApiError::internal("unknown one-time token kind")),
    };
    let raw = crate::store::random_token("ot", 32)?;
    prune(auth, now);
    // Issuing a new token supersedes older unused tokens of the same kind.
    auth.tokens.retain(|token| {
        !(token.account_id == account_id && token.kind == kind && token.used_at.is_none())
    });
    auth.tokens.push(OneTimeToken {
        id: crate::store::random_token("tok", 12)?,
        kind: kind.to_string(),
        token_hash: crate::store::sha256_hex(raw.as_bytes()),
        account_id: account_id.to_string(),
        email: email.to_string(),
        pending_email: pending_email.map(str::to_string),
        created_at: now,
        expires_at: now.saturating_add(ttl),
        used_at: None,
    });
    Ok(raw)
}

pub fn consume_token(
    auth: &mut AuthStore,
    kind: &str,
    raw: &str,
    now: u64,
) -> Option<OneTimeToken> {
    if raw.is_empty() || raw.len() > 256 {
        return None;
    }
    let hash = crate::store::sha256_hex(raw.as_bytes());
    let token = auth
        .tokens
        .iter_mut()
        .find(|token| token.kind == kind && token.token_hash == hash)?;
    if token.used_at.is_some() || token.expires_at <= now {
        return None;
    }
    token.used_at = Some(now);
    Some(token.clone())
}

pub fn invalidate_for_account(auth: &mut AuthStore, account_id: &str) {
    auth.tokens.retain(|token| token.account_id != account_id);
}

pub fn purge_expired(auth: &mut AuthStore, now: u64) {
    prune(auth, now);
}

fn prune(auth: &mut AuthStore, now: u64) {
    let retention = VERIFY_TTL_SECONDS;
    auth.tokens.retain(|token| {
        let expired_long_ago = token.expires_at.saturating_add(retention) <= now;
        let used_long_ago = token
            .used_at
            .is_some_and(|used| used.saturating_add(retention) <= now);
        !(expired_long_ago || used_long_ago)
    });
    if auth.tokens.len() <= MAX_TOKENS {
        return;
    }
    auth.tokens.sort_by_key(|token| token.created_at);
    let excess = auth.tokens.len() - MAX_TOKENS;
    auth.tokens.drain(0..excess);
}
