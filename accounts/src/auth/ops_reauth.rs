//! Reauthentication for sensitive operations. Verifies the password outside
//! the store lock (Argon2 is expensive), then requires a current TOTP code or
//! unused recovery code when MFA is enabled. Failures are throttled per email
//! hash, client key and account MFA key.

use crate::auth::model::SessionRecord;
use crate::auth::password::verify_password;
use crate::auth::{audit, mfa, session, throttle};
use crate::error::ApiError;
use crate::http::Request;
use crate::server::AccountService;
use crate::store::Account;

pub struct ReauthInput<'a> {
    pub password: &'a str,
    pub code: &'a str,
    pub recovery_code: &'a str,
}

pub fn require_reauth(session: &SessionRecord, now: u64) -> Result<(), ApiError> {
    if session::reauth_recent(session, now) {
        return Ok(());
    }
    Err(ApiError::new(
        403,
        "reauth_required",
        "confirm your password again before this action",
    ))
}

pub fn reauth(
    service: &AccountService,
    request: &Request,
    session: &SessionRecord,
    input: &ReauthInput<'_>,
) -> Result<(), ApiError> {
    let now = service.now();
    let account = load_account(service, &session.account_id)?;
    confirm_credentials(service, request, &account, input, now, "reauth")?;
    service.store.with(|data| {
        if let Some(item) = data
            .auth
            .sessions
            .iter_mut()
            .find(|item| item.id == session.id && item.account_id == session.account_id)
        {
            item.reauthenticated_at = Some(now);
        }
        Ok(())
    })
}

/// Verify the account password and second factor. Never reveals which factor
/// failed to an unauthenticated caller; an authenticated caller missing the
/// second factor receives `mfa_required` without consuming an attempt.
pub fn confirm_credentials(
    service: &AccountService,
    request: &Request,
    account: &Account,
    input: &ReauthInput<'_>,
    now: u64,
    event: &str,
) -> Result<(), ApiError> {
    let email_key = throttle::throttle_key(&account.email);
    let client_key = throttle::client_key(request, service.auth.trusted_proxy);
    if locked(service, &email_key, client_key.as_deref(), now)? {
        return Err(ApiError::too_many());
    }
    if !verify_password(
        account.password_hash.as_deref().unwrap_or(""),
        input.password,
    ) {
        record_password_failure(
            service,
            &email_key,
            client_key.as_deref(),
            &account.id,
            event,
            now,
        )?;
        return Err(ApiError::unauthorized("the password is incorrect"));
    }
    let mfa_key = format!("mfa:{}", account.id);
    if locked(service, &mfa_key, None, now)? {
        return Err(ApiError::too_many());
    }
    service.store.with(|data| {
        let outcome = mfa::verify_second_factor_in(
            &mut data.auth,
            &account.id,
            input.code,
            input.recovery_code,
            now,
        );
        finish_factor(
            data,
            &account.id,
            event,
            outcome,
            &email_key,
            client_key.as_deref(),
            &mfa_key,
            now,
        )
    })
}

fn locked(
    service: &AccountService,
    email_key: &str,
    client_key: Option<&str>,
    now: u64,
) -> Result<bool, ApiError> {
    service.store.read(|data| {
        throttle::lock_remaining(&data.auth, email_key, now) > 0
            || client_key.is_some_and(|key| throttle::lock_remaining(&data.auth, key, now) > 0)
    })
}

fn record_password_failure(
    service: &AccountService,
    email_key: &str,
    client_key: Option<&str>,
    account_id: &str,
    event: &str,
    now: u64,
) -> Result<(), ApiError> {
    service.store.with(|data| {
        throttle::record_failure(&mut data.auth, email_key, now);
        if let Some(key) = client_key {
            throttle::record_failure(&mut data.auth, key, now);
        }
        audit::record(
            &mut data.auth,
            now,
            event,
            Some(account_id),
            "denied",
            Some("bad_password"),
        );
        Ok(())
    })
}

#[allow(clippy::too_many_arguments)]
fn finish_factor(
    data: &mut crate::store::StoreData,
    account_id: &str,
    event: &str,
    outcome: Result<mfa::FactorResult, ApiError>,
    email_key: &str,
    client_key: Option<&str>,
    mfa_key: &str,
    now: u64,
) -> Result<(), ApiError> {
    match outcome {
        Ok(mfa::FactorResult::NotRequired | mfa::FactorResult::Totp) => {
            clear_success(data, email_key, client_key, mfa_key);
            audit::record(&mut data.auth, now, event, Some(account_id), "ok", None);
            Ok(())
        }
        Ok(mfa::FactorResult::Recovery) => {
            clear_success(data, email_key, client_key, mfa_key);
            audit::record(
                &mut data.auth,
                now,
                "mfa_recovery_code_used",
                Some(account_id),
                "ok",
                None,
            );
            audit::record(&mut data.auth, now, event, Some(account_id), "ok", None);
            Ok(())
        }
        Ok(mfa::FactorResult::Missing) => Err(ApiError::new(
            403,
            "mfa_required",
            "enter your authenticator code to continue",
        )),
        Err(error) => {
            throttle::record_failure(&mut data.auth, mfa_key, now);
            audit::record(
                &mut data.auth,
                now,
                event,
                Some(account_id),
                "denied",
                Some("bad_mfa_code"),
            );
            Err(error)
        }
    }
}

fn clear_success(
    data: &mut crate::store::StoreData,
    email_key: &str,
    client_key: Option<&str>,
    mfa_key: &str,
) {
    throttle::clear_failures(&mut data.auth, email_key);
    if let Some(key) = client_key {
        throttle::clear_failures(&mut data.auth, key);
    }
    throttle::clear_failures(&mut data.auth, mfa_key);
}

fn load_account(service: &AccountService, account_id: &str) -> Result<Account, ApiError> {
    service.store.read(|data| {
        data.accounts
            .iter()
            .find(|account| account.id == account_id)
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("the session is no longer valid"))
    })?
}
