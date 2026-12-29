//! Service-level TOTP MFA flows: enrollment, confirmation, sign-in challenge
//! verification, reauthentication second factor and recovery-code rotation.
//! Secrets and recovery codes are returned only once, at enrollment or
//! regeneration; audit events never contain them.

use serde_json::{Value, json};

use crate::auth::model::SessionRecord;
use crate::auth::ops::SessionCookies;
use crate::auth::{audit, mfa, session, throttle, totp};
use crate::error::ApiError;
use crate::server::AccountService;
use crate::store::StoreData;

pub struct Enrollment {
    pub secret: String,
    pub uri: String,
}

pub fn status(service: &AccountService, session: &SessionRecord) -> Result<Value, ApiError> {
    service
        .store
        .read(|data| match data.auth.mfa.get(&session.account_id) {
            Some(record) => record.view(),
            None => json!({"enabled": false, "recovery_codes_remaining": 0}),
        })
}

/// Return the pending (unconfirmed) enrollment secret for the account page
/// after a failed confirmation. A confirmed secret is never returned.
pub fn pending_enrollment(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<Option<Enrollment>, ApiError> {
    let loaded = service.store.read(|data| {
        let Some(account) = data
            .accounts
            .iter()
            .find(|account| account.id == session.account_id)
        else {
            return Ok(None);
        };
        let secret = data
            .auth
            .mfa
            .get(&session.account_id)
            .filter(|record| !record.confirmed)
            .map(|record| record.secret.clone());
        Ok(secret.map(|secret| (account.email.clone(), secret)))
    })??;
    Ok(loaded.map(|(email, secret)| {
        let uri = totp::otpauth_uri(&email, &secret);
        Enrollment { secret, uri }
    }))
}

pub fn enroll(service: &AccountService, session: &SessionRecord) -> Result<Enrollment, ApiError> {
    let now = service.now();
    super::ops_manage::require_reauth(session, now)?;
    let account = service.store.read(|data| {
        data.accounts
            .iter()
            .find(|account| account.id == session.account_id)
            .map(|account| account.email.clone())
            .ok_or_else(|| ApiError::unauthorized("the session is no longer valid"))
    })??;
    let secret = service.store.with(|data| {
        let secret = mfa::begin_enrollment(&mut data.auth, &session.account_id, now)?;
        audit::record(
            &mut data.auth,
            now,
            "mfa_enrollment_started",
            Some(&session.account_id),
            "ok",
            None,
        );
        Ok(secret)
    })?;
    let uri = totp::otpauth_uri(&account, &secret);
    Ok(Enrollment { secret, uri })
}

pub fn confirm(
    service: &AccountService,
    session: &SessionRecord,
    code: &str,
) -> Result<Vec<String>, ApiError> {
    let now = service.now();
    service.store.with(|data| {
        let codes = mfa::confirm_enrollment(&mut data.auth, &session.account_id, code, now)?;
        audit::record(
            &mut data.auth,
            now,
            "mfa_enabled",
            Some(&session.account_id),
            "ok",
            None,
        );
        Ok(codes)
    })
}

pub fn disable(service: &AccountService, session: &SessionRecord) -> Result<(), ApiError> {
    let now = service.now();
    super::ops_manage::require_reauth(session, now)?;
    service.store.with(|data| {
        let removed = data.auth.mfa.remove(&session.account_id).is_some();
        audit::record(
            &mut data.auth,
            now,
            "mfa_disabled",
            Some(&session.account_id),
            if removed { "ok" } else { "not_enabled" },
            None,
        );
        Ok(())
    })
}

pub fn regenerate_recovery_codes(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<Vec<String>, ApiError> {
    let now = service.now();
    super::ops_manage::require_reauth(session, now)?;
    service.store.with(|data| {
        let codes = mfa::regenerate_recovery_codes(&mut data.auth, &session.account_id, now)?;
        audit::record(
            &mut data.auth,
            now,
            "mfa_recovery_codes_rotated",
            Some(&session.account_id),
            "ok",
            None,
        );
        Ok(codes)
    })
}

/// Verify the second factor during sign-in and create the session in one
/// store transaction. A wrong code increments the challenge counter and a
/// progressive account-scoped throttle; a valid code consumes the challenge.
pub fn verify_signin(
    service: &AccountService,
    raw_challenge: &str,
    code: &str,
    recovery_code: &str,
    label: &str,
) -> Result<SessionCookies, ApiError> {
    let now = service.now();
    let issued = service
        .store
        .with(|data| verify_challenge_in(data, raw_challenge, code, recovery_code, label, now))?;
    Ok(issued.into())
}

fn verify_challenge_in(
    data: &mut StoreData,
    raw_challenge: &str,
    code: &str,
    recovery_code: &str,
    label: &str,
    now: u64,
) -> Result<session::Issued, ApiError> {
    let Some(index) = mfa::find_challenge(&data.auth, raw_challenge) else {
        return Err(challenge_error());
    };
    if data.auth.mfa_challenges[index].expires_at <= now {
        data.auth.mfa_challenges.remove(index);
        return Err(challenge_error());
    }
    let account_id = data.auth.mfa_challenges[index].account_id.clone();
    let saved_label = data.auth.mfa_challenges[index].label.clone();
    let key = format!("mfa:{account_id}");
    if throttle::lock_remaining(&data.auth, &key, now) > 0 {
        return Err(ApiError::too_many());
    }
    let outcome =
        mfa::verify_second_factor_in(&mut data.auth, &account_id, code, recovery_code, now);
    match outcome {
        Ok(factor @ (mfa::FactorResult::Totp | mfa::FactorResult::Recovery)) => challenge_success(
            data,
            index,
            &account_id,
            &key,
            factor,
            &saved_label,
            label,
            now,
        ),
        other => Err(challenge_failure(
            data,
            index,
            &account_id,
            &key,
            match other {
                Err(error) => error,
                _ => mfa::code_error(),
            },
            now,
        )),
    }
}

#[allow(clippy::too_many_arguments)]
fn challenge_success(
    data: &mut StoreData,
    index: usize,
    account_id: &str,
    key: &str,
    factor: mfa::FactorResult,
    saved_label: &str,
    label: &str,
    now: u64,
) -> Result<session::Issued, ApiError> {
    data.auth.mfa_challenges.remove(index);
    throttle::clear_failures(&mut data.auth, key);
    let chosen = if saved_label.is_empty() {
        label
    } else {
        saved_label
    };
    let issued = session::build_and_push(data, account_id, chosen, now)?;
    if matches!(factor, mfa::FactorResult::Recovery) {
        audit::record(
            &mut data.auth,
            now,
            "mfa_recovery_code_used",
            Some(account_id),
            "ok",
            None,
        );
    }
    audit::record(
        &mut data.auth,
        now,
        "mfa_verified",
        Some(account_id),
        "ok",
        None,
    );
    audit::record(&mut data.auth, now, "signin", Some(account_id), "ok", None);
    Ok(issued)
}

fn challenge_failure(
    data: &mut StoreData,
    index: usize,
    account_id: &str,
    key: &str,
    mistake: ApiError,
    now: u64,
) -> ApiError {
    let too_many = {
        let challenge = &mut data.auth.mfa_challenges[index];
        challenge.attempts = challenge.attempts.saturating_add(1);
        challenge.attempts >= mfa::MAX_CHALLENGE_ATTEMPTS
    };
    if too_many {
        data.auth.mfa_challenges.remove(index);
    }
    throttle::record_failure(&mut data.auth, key, now);
    audit::record(
        &mut data.auth,
        now,
        "mfa_verified",
        Some(account_id),
        "denied",
        Some(if too_many {
            "challenge_invalidated"
        } else {
            "bad_code"
        }),
    );
    if too_many {
        ApiError::new(
            401,
            "mfa_challenge_invalid",
            "too many incorrect codes; sign in again",
        )
    } else {
        mistake
    }
}

fn challenge_error() -> ApiError {
    ApiError::new(
        401,
        "mfa_challenge_invalid",
        "the sign-in challenge is invalid or has expired; sign in again",
    )
}
