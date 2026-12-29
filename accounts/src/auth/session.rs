//! Server-side sessions with hashed access/refresh tokens, rotation, replay
//! detection, absolute expiry and per-session CSRF tokens.

use serde_json::Value;

use crate::auth::audit;
use crate::auth::model::SessionRecord;
use crate::error::ApiError;
use crate::store::{Store, random_token, sha256_hex};

pub const ACCESS_TTL_SECONDS: u64 = 900;
pub const REFRESH_TTL_SECONDS: u64 = 14 * 24 * 60 * 60;
pub const ABSOLUTE_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;
pub const REAUTH_WINDOW_SECONDS: u64 = 300;
const MAX_SESSIONS_PER_ACCOUNT: usize = 20;

pub struct Issued {
    pub session: SessionRecord,
    pub access: String,
    pub refresh: String,
}

pub enum Rotation {
    Rotated(Box<Issued>),
    ReuseRevoked,
    Invalid,
}

pub fn create(store: &Store, account_id: &str, label: &str, now: u64) -> Result<Issued, ApiError> {
    let issued = build_record(account_id, label, now)?;
    let record = issued.session.clone();
    store.with(|data| {
        data.auth
            .sessions
            .retain(|session| session.absolute_expires_at > now);
        let mut existing: Vec<(u64, String)> = data
            .auth
            .sessions
            .iter()
            .filter(|session| session.account_id == account_id)
            .map(|session| (session.created_at, session.id.clone()))
            .collect();
        if existing.len() >= MAX_SESSIONS_PER_ACCOUNT {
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
        data.auth.sessions.push(record);
        Ok(())
    })?;
    Ok(issued)
}

pub fn issue_for_session(
    store: &Store,
    account_id: &str,
    label: &str,
    now: u64,
) -> Result<Issued, ApiError> {
    create(store, account_id, label, now)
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
            .find(|session| {
                session.access_hash == hash
                    && session.access_expires_at > now
                    && session.absolute_expires_at > now
            })
            .cloned())
    })?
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

/// Rotate access and refresh tokens. A refresh token from the previous
/// rotation that is presented again proves theft or reuse: the whole session
/// is revoked immediately.
pub fn rotate(store: &Store, raw_refresh: &str, now: u64) -> Result<Rotation, ApiError> {
    if raw_refresh.is_empty() || raw_refresh.len() > 512 {
        return Ok(Rotation::Invalid);
    }
    let hash = sha256_hex(raw_refresh.as_bytes());
    store.with(|data| {
        if let Some(index) = data
            .auth
            .sessions
            .iter()
            .position(|session| session.previous_refresh_hash.as_deref() == Some(hash.as_str()))
        {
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
        let session = &mut data.auth.sessions[index];
        let (access, refresh) = apply_rotation(session, now)?;
        let account_id = session.account_id.clone();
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
    })
}

fn apply_rotation(session: &mut SessionRecord, now: u64) -> Result<(String, String), ApiError> {
    let new_access = random_token("hs", 32)?;
    let new_refresh = random_token("hr", 32)?;
    session.previous_refresh_hash = Some(session.refresh_hash.clone());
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
) -> Result<Vec<Value>, ApiError> {
    store.read(|data| {
        let mut sessions: Vec<&SessionRecord> = data
            .auth
            .sessions
            .iter()
            .filter(|session| session.account_id == account_id && session.absolute_expires_at > now)
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.created_at));
        Ok(sessions
            .into_iter()
            .map(|session| session.view(now, current_id))
            .collect())
    })?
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
