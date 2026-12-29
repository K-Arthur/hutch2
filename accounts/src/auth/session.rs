//! Server-side sessions with hashed access/refresh tokens, rotation, replay
//! detection, a short concurrent-refresh grace window, absolute expiry and
//! per-session CSRF tokens.

use crate::auth::audit;
use crate::auth::model::{SessionRecord, SessionSummary};
use crate::error::ApiError;
use crate::store::{Store, StoreData, random_token, sha256_hex};

pub const ACCESS_TTL_SECONDS: u64 = 900;
pub const REFRESH_TTL_SECONDS: u64 = 14 * 24 * 60 * 60;
pub const ABSOLUTE_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;
pub const REAUTH_WINDOW_SECONDS: u64 = 300;
/// A rotated refresh token presented again within this window is treated as a
/// concurrent tab refresh: rejected without revoking the session. Reuse after
/// the window revokes the session as suspected theft.
pub const REFRESH_REUSE_GRACE_SECONDS: u64 = 5;
const MAX_SESSIONS_PER_ACCOUNT: usize = 20;

pub struct Issued {
    pub session: SessionRecord,
    pub access: String,
    pub refresh: String,
}

pub enum Rotation {
    Rotated(Box<Issued>),
    /// Previous refresh token reused inside the concurrent-refresh grace window.
    Stale,
    /// Previous refresh token reused after the grace window: session revoked.
    ReuseRevoked,
    Invalid,
}

/// Build a session record and append it inside an existing store transaction.
pub fn build_and_push(
    data: &mut StoreData,
    account_id: &str,
    label: &str,
    now: u64,
) -> Result<Issued, ApiError> {
    data.auth
        .sessions
        .retain(|session| session.absolute_expires_at > now);
    evict_oldest(data, account_id);
    let issued = build_record(account_id, label, now)?;
    data.auth.sessions.push(issued.session.clone());
    Ok(issued)
}

pub fn create(store: &Store, account_id: &str, label: &str, now: u64) -> Result<Issued, ApiError> {
    store.with(|data| build_and_push(data, account_id, label, now))
}

fn evict_oldest(data: &mut StoreData, account_id: &str) {
    let mut existing: Vec<(u64, String)> = data
        .auth
        .sessions
        .iter()
        .filter(|session| session.account_id == account_id)
        .map(|session| (session.created_at, session.id.clone()))
        .collect();
    if existing.len() < MAX_SESSIONS_PER_ACCOUNT {
        return;
    }
    existing.sort();
    let excess = existing.len() + 1 - MAX_SESSIONS_PER_ACCOUNT;
    let drop_ids: std::collections::HashSet<String> = existing
        .into_iter()
        .take(excess)
        .map(|(_, id)| id)
        .collect();
    data.auth
        .sessions
        .retain(|session| !drop_ids.contains(&session.id));
}

fn build_record(account_id: &str, label: &str, now: u64) -> Result<Issued, ApiError> {
    let access = random_token("hs", 32)?;
    let refresh = random_token("hr", 32)?;
    let session = SessionRecord {
        id: random_token("sid", 12)?,
        account_id: account_id.to_string(),
        access_hash: sha256_hex(access.as_bytes()),
        refresh_hash: sha256_hex(refresh.as_bytes()),
        previous_refresh_hash: None,
        previous_refresh_grace_until: 0,
        previous_access_hash: None,
        previous_access_expires_at: 0,
        csrf_token: random_token("csrf", 24)?,
        created_at: now,
        last_seen_at: now,
        access_expires_at: now.saturating_add(ACCESS_TTL_SECONDS),
        refresh_expires_at: now.saturating_add(REFRESH_TTL_SECONDS),
        absolute_expires_at: now.saturating_add(ABSOLUTE_TTL_SECONDS),
        label: sanitize_label(label),
        reauthenticated_at: None,
    };
    Ok(Issued {
        session,
        access,
        refresh,
    })
}

pub fn find_by_access(
    store: &Store,
    raw_access: &str,
    now: u64,
) -> Result<Option<SessionRecord>, ApiError> {
    if raw_access.is_empty() || raw_access.len() > 512 {
        return Ok(None);
    }
    let hash = sha256_hex(raw_access.as_bytes());
    store.read(|data| {
        Ok(data
            .auth
            .sessions
            .iter()
            .find(|session| access_matches(session, &hash, now))
            .cloned())
    })?
}

fn access_matches(session: &SessionRecord, hash: &str, now: u64) -> bool {
    if session.absolute_expires_at <= now {
        return false;
    }
    let current = session.access_hash == hash && session.access_expires_at > now;
    let previous = session.previous_access_hash.as_deref() == Some(hash)
        && session.previous_access_expires_at > now;
    current || previous
}

pub fn find_by_refresh(
    store: &Store,
    raw_refresh: &str,
    now: u64,
) -> Result<Option<SessionRecord>, ApiError> {
    if raw_refresh.is_empty() || raw_refresh.len() > 512 {
        return Ok(None);
    }
    let hash = sha256_hex(raw_refresh.as_bytes());
    store.read(|data| {
        Ok(data
            .auth
            .sessions
            .iter()
            .find(|session| {
                session.refresh_hash == hash
                    && session.refresh_expires_at > now
                    && session.absolute_expires_at > now
            })
            .cloned())
    })?
}

/// Find the session that a refresh cookie belongs to (current or previously
/// rotated token) so the CSRF check can run before rotation.
pub fn find_for_refresh_csrf(
    store: &Store,
    raw_refresh: &str,
) -> Result<Option<SessionRecord>, ApiError> {
    if raw_refresh.is_empty() || raw_refresh.len() > 512 {
        return Ok(None);
    }
    let hash = sha256_hex(raw_refresh.as_bytes());
    store.read(|data| {
        Ok(data
            .auth
            .sessions
            .iter()
            .find(|session| {
                session.refresh_hash == hash
                    || session.previous_refresh_hash.as_deref() == Some(hash.as_str())
            })
            .cloned())
    })?
}

pub fn rotate(store: &Store, raw_refresh: &str, now: u64) -> Result<Rotation, ApiError> {
    store.with(|data| rotate_in(data, raw_refresh, now))
}

pub fn rotate_in(data: &mut StoreData, raw_refresh: &str, now: u64) -> Result<Rotation, ApiError> {
    if raw_refresh.is_empty() || raw_refresh.len() > 512 {
        return Ok(Rotation::Invalid);
    }
    let hash = sha256_hex(raw_refresh.as_bytes());
    if let Some(index) = data
        .auth
        .sessions
        .iter()
        .position(|session| session.previous_refresh_hash.as_deref() == Some(hash.as_str()))
    {
        if now <= data.auth.sessions[index].previous_refresh_grace_until {
            return Ok(Rotation::Stale);
        }
        let session = data.auth.sessions.remove(index);
        audit::record(
            &mut data.auth,
            now,
            "refresh_reuse",
            Some(&session.account_id),
            "denied",
            Some("session revoked after refresh token reuse"),
        );
        return Ok(Rotation::ReuseRevoked);
    }
    let Some(index) = data
        .auth
        .sessions
        .iter()
        .position(|session| session.refresh_hash == hash)
    else {
        return Ok(Rotation::Invalid);
    };
    let expired = {
        let session = &data.auth.sessions[index];
        session.refresh_expires_at <= now || session.absolute_expires_at <= now
    };
    if expired {
        data.auth.sessions.remove(index);
        return Ok(Rotation::Invalid);
    }
    let account_id = data.auth.sessions[index].account_id.clone();
    let session = &mut data.auth.sessions[index];
    let (access, refresh) = apply_rotation(session, now)?;
    let record = session.clone();
    audit::record(
        &mut data.auth,
        now,
        "refresh_rotated",
        Some(&account_id),
        "ok",
        None,
    );
    Ok(Rotation::Rotated(Box::new(Issued {
        session: record,
        access,
        refresh,
    })))
}

fn apply_rotation(session: &mut SessionRecord, now: u64) -> Result<(String, String), ApiError> {
    let new_access = random_token("hs", 32)?;
    let new_refresh = random_token("hr", 32)?;
    session.previous_access_hash = Some(session.access_hash.clone());
    session.previous_access_expires_at = session.access_expires_at;
    session.previous_refresh_hash = Some(session.refresh_hash.clone());
    session.previous_refresh_grace_until = now.saturating_add(REFRESH_REUSE_GRACE_SECONDS);
    session.access_hash = sha256_hex(new_access.as_bytes());
    session.refresh_hash = sha256_hex(new_refresh.as_bytes());
    session.access_expires_at = now.saturating_add(ACCESS_TTL_SECONDS);
    session.refresh_expires_at = now
        .saturating_add(REFRESH_TTL_SECONDS)
        .min(session.absolute_expires_at);
    session.last_seen_at = now;
    Ok((new_access, new_refresh))
}

pub fn revoke_by_id(store: &Store, account_id: &str, session_id: &str) -> Result<bool, ApiError> {
    store.with(|data| {
        let before = data.auth.sessions.len();
        data.auth
            .sessions
            .retain(|session| !(session.id == session_id && session.account_id == account_id));
        Ok(data.auth.sessions.len() != before)
    })
}

pub fn revoke_others(
    store: &Store,
    account_id: &str,
    keep_session_id: &str,
) -> Result<usize, ApiError> {
    store.with(|data| {
        let before = data.auth.sessions.len();
        data.auth
            .sessions
            .retain(|session| !(session.account_id == account_id && session.id != keep_session_id));
        Ok(before - data.auth.sessions.len())
    })
}

pub fn revoke_all_for_account(store: &Store, account_id: &str) -> Result<usize, ApiError> {
    store.with(|data| {
        let before = data.auth.sessions.len();
        data.auth
            .sessions
            .retain(|session| session.account_id != account_id);
        Ok(before - data.auth.sessions.len())
    })
}

pub fn list_for_account(
    store: &Store,
    account_id: &str,
    current_id: Option<&str>,
    now: u64,
) -> Result<Vec<SessionSummary>, ApiError> {
    store.read(|data| {
        let mut sessions: Vec<&SessionRecord> = data
            .auth
            .sessions
            .iter()
            .filter(|session| session.account_id == account_id && session.absolute_expires_at > now)
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.created_at));
        sessions
            .into_iter()
            .map(|session| session.summary(current_id))
            .collect()
    })
}

pub fn mark_reauth(store: &Store, session_id: &str, now: u64) -> Result<(), ApiError> {
    store.with(|data| {
        if let Some(session) = data
            .auth
            .sessions
            .iter_mut()
            .find(|session| session.id == session_id)
        {
            session.reauthenticated_at = Some(now);
        }
        Ok(())
    })
}

pub fn reauth_recent(session: &SessionRecord, now: u64) -> bool {
    session
        .reauthenticated_at
        .is_some_and(|at| now.saturating_sub(at) <= REAUTH_WINDOW_SECONDS)
}

fn sanitize_label(label: &str) -> String {
    label
        .chars()
        .filter(|ch| !ch.is_control())
        .take(80)
        .collect()
}
