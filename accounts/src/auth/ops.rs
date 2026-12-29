//! Sign-in, session refresh and sign-out operations. Passwords are verified
//! with Argon2id; unknown emails pay the same verification cost; failures are
//! generic and throttled per normalized email hash (and client key behind a
//! trusted proxy).

use crate::auth::cookies::ACCESS_COOKIE;
use crate::auth::model::SessionRecord;
use crate::auth::password::{dummy_verify, verify_password};
use crate::auth::session::{self, Issued};
use crate::auth::{mfa, throttle};
use crate::error::ApiError;
use crate::http::Request;
use crate::server::AccountService;
use crate::store::{Account, StoreData};

pub struct SessionCookies {
    pub access: String,
    pub refresh: String,
    pub csrf: String,
    pub session: SessionRecord,
}

impl From<Issued> for SessionCookies {
    fn from(issued: Issued) -> Self {
        Self {
            csrf: issued.session.csrf_token.clone(),
            access: issued.access,
            refresh: issued.refresh,
            session: issued.session,
        }
    }
}

pub enum SigninOutcome {
    Session(Box<SessionCookies>),
    MfaRequired { challenge: String, expires_at: u64 },
}

pub enum RefreshOutcome {
    Refreshed(Box<SessionCookies>),
    /// Concurrent refresh already rotated the tokens; keep the session.
    Stale,
    /// Invalid or replayed refresh token; cookies should be cleared.
    Invalid,
}

pub fn normalize_account_email(email: &str) -> Result<String, ApiError> {
    let normalized = throttle::normalize_email(email);
    if normalized.is_empty() || normalized.len() > 320 || normalized.chars().any(char::is_control) {
        return Err(ApiError::bad_request("a valid email address is required"));
    }
    let (local, domain) = normalized
        .split_once('@')
        .ok_or_else(|| ApiError::bad_request("a valid email address is required"))?;
    if local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return Err(ApiError::bad_request("a valid email address is required"));
    }
    Ok(normalized)
}

pub(super) fn find_by_email<'a>(data: &'a StoreData, email: &str) -> Option<&'a Account> {
    let target = throttle::normalize_email(email);
    data.accounts
        .iter()
        .find(|account| throttle::normalize_email(&account.email) == target)
}

pub(super) fn find_by_email_mut<'a>(
    data: &'a mut StoreData,
    email: &str,
) -> Option<&'a mut Account> {
    let target = throttle::normalize_email(email);
    data.accounts
        .iter_mut()
        .find(|account| throttle::normalize_email(&account.email) == target)
}

pub(super) fn find_by_id_mut<'a>(
    data: &'a mut StoreData,
    account_id: &str,
) -> Option<&'a mut Account> {
    data.accounts
        .iter_mut()
        .find(|account| account.id == account_id)
}

pub fn signin(
    service: &AccountService,
    request: &Request,
    email: &str,
    password: &str,
    label: &str,
) -> Result<SigninOutcome, ApiError> {
    let email = throttle::normalize_email(email);
    let email_key = throttle::throttle_key(&email);
    let client_key = throttle::client_key(request, service.auth.trusted_proxy);
    let now = service.now();
    ensure_not_locked(service, &email_key, client_key.as_deref(), now)?;
    let candidate = service.store.read(|data| {
        find_by_email(data, &email).map(|account| Candidate {
            id: account.id.clone(),
            password_hash: account.password_hash.clone(),
            email_verified: account.email_verified,
            mfa_enabled: data
                .auth
                .mfa
                .get(&account.id)
                .is_some_and(|record| record.confirmed),
        })
    })?;
    if !verify_candidate(&candidate, password) {
        record_failed_signin(
            service,
            &email_key,
            client_key.as_deref(),
            candidate.as_ref(),
            now,
        )?;
        return Err(ApiError::unauthorized("the email or password is incorrect"));
    }
    let candidate = candidate.expect("verified candidate");
    if service.auth.require_email_verification && !candidate.email_verified {
        record_audit(
            service,
            now,
            "signin",
            Some(&candidate.id),
            "denied",
            Some("unverified"),
        )?;
        return Err(ApiError::forbidden(
            "email_verification_required",
            "verify your email address before signing in",
        ));
    }
    clear_throttle(service, &email_key, client_key.as_deref())?;
    if candidate.mfa_enabled {
        return start_mfa_challenge(service, &candidate.id, label, now);
    }
    let issued = session::create(&service.store, &candidate.id, label, now)?;
    record_audit(service, now, "signin", Some(&candidate.id), "ok", None)?;
    Ok(SigninOutcome::Session(Box::new(issued.into())))
}

struct Candidate {
    id: String,
    password_hash: Option<String>,
    email_verified: bool,
    mfa_enabled: bool,
}

fn verify_candidate(candidate: &Option<Candidate>, password: &str) -> bool {
    match candidate {
        Some(candidate) => match &candidate.password_hash {
            Some(hash) => verify_password(hash, password),
            None => {
                dummy_verify(password);
                false
            }
        },
        None => {
            dummy_verify(password);
            false
        }
    }
}

fn ensure_not_locked(
    service: &AccountService,
    email_key: &str,
    client_key: Option<&str>,
    now: u64,
) -> Result<(), ApiError> {
    let locked = service.store.read(|data| {
        throttle::lock_remaining(&data.auth, email_key, now) > 0
            || client_key.is_some_and(|key| throttle::lock_remaining(&data.auth, key, now) > 0)
    })?;
    if locked {
        return Err(ApiError::too_many());
    }
    Ok(())
}

fn record_failed_signin(
    service: &AccountService,
    email_key: &str,
    client_key: Option<&str>,
    candidate: Option<&Candidate>,
    now: u64,
) -> Result<(), ApiError> {
    service.store.with(|data| {
        let locked_until = throttle::record_failure(&mut data.auth, email_key, now);
        if let Some(key) = client_key {
            throttle::record_failure(&mut data.auth, key, now);
        }
        crate::auth::audit::record(
            &mut data.auth,
            now,
            "signin",
            candidate.map(|candidate| candidate.id.as_str()),
            "denied",
            Some(if locked_until > now {
                "locked"
            } else {
                "bad_credentials"
            }),
        );
        Ok(())
    })
}

fn clear_throttle(
    service: &AccountService,
    email_key: &str,
    client_key: Option<&str>,
) -> Result<(), ApiError> {
    service.store.with(|data| {
        throttle::clear_failures(&mut data.auth, email_key);
        if let Some(key) = client_key {
            throttle::clear_failures(&mut data.auth, key);
        }
        Ok(())
    })
}

fn start_mfa_challenge(
    service: &AccountService,
    account_id: &str,
    label: &str,
    now: u64,
) -> Result<SigninOutcome, ApiError> {
    let (challenge, expires_at) = service.store.with(|data| {
        let (raw, record) = mfa::create_challenge(&mut data.auth, account_id, label, now)?;
        crate::auth::audit::record(
            &mut data.auth,
            now,
            "signin",
            Some(account_id),
            "mfa_pending",
            None,
        );
        Ok((raw, record.expires_at))
    })?;
    Ok(SigninOutcome::MfaRequired {
        challenge,
        expires_at,
    })
}

pub fn refresh(service: &AccountService, raw_refresh: &str) -> Result<RefreshOutcome, ApiError> {
    let now = service.now();
    match session::rotate(&service.store, raw_refresh, now)? {
        session::Rotation::Rotated(issued) => {
            Ok(RefreshOutcome::Refreshed(Box::new((*issued).into())))
        }
        session::Rotation::Stale => Ok(RefreshOutcome::Stale),
        session::Rotation::ReuseRevoked | session::Rotation::Invalid => Ok(RefreshOutcome::Invalid),
    }
}

pub fn signout(
    service: &AccountService,
    session_id: &str,
    account_id: &str,
) -> Result<(), ApiError> {
    let now = service.now();
    let removed = session::revoke_by_id(&service.store, account_id, session_id)?;
    record_audit(
        service,
        now,
        "signout",
        Some(account_id),
        if removed { "ok" } else { "not_found" },
        None,
    )
}

pub fn session_from_access_request(
    service: &AccountService,
    request: &Request,
) -> Result<Option<SessionRecord>, ApiError> {
    let Some(token) = crate::auth::cookies::cookie_value(request, ACCESS_COOKIE) else {
        return Ok(None);
    };
    session::find_by_access(&service.store, &token, service.now())
}

pub fn record_audit(
    service: &AccountService,
    now: u64,
    event: &str,
    account_id: Option<&str>,
    outcome: &str,
    detail: Option<&str>,
) -> Result<(), ApiError> {
    service.store.with(|data| {
        crate::auth::audit::record(&mut data.auth, now, event, account_id, outcome, detail);
        Ok(())
    })
}

/// Generic response used by sign-up and reset requests so callers cannot tell
/// whether an email is registered.
pub fn generic_accepted() -> serde_json::Value {
    serde_json::json!({
        "status": "accepted",
        "message": "If that address can be used, check your email for the next step."
    })
}
