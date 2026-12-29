//! Password change, password reset and email verification. One-time tokens
//! are stored hashed, consumed atomically and expire; completing a reset
//! revokes every session and invalidates remaining tokens but never disables
//! MFA, so recovery cannot bypass a second factor.

use crate::auth::model::SessionRecord;
use crate::auth::ops::{find_by_email_mut, find_by_id_mut, normalize_account_email};
use crate::auth::ops_manage::ReauthInput;
use crate::auth::ops_reauth::confirm_credentials;
use crate::auth::password::{hash_password, validate_password};
use crate::auth::{audit, mail, throttle, tokens};
use crate::error::ApiError;
use crate::http::Request;
use crate::server::AccountService;

pub struct PasswordChangeInput<'a> {
    pub current_password: &'a str,
    pub new_password: &'a str,
    pub code: &'a str,
    pub recovery_code: &'a str,
}

pub fn change_password(
    service: &AccountService,
    request: &Request,
    session: &SessionRecord,
    input: &PasswordChangeInput<'_>,
) -> Result<(), ApiError> {
    validate_password(input.new_password)?;
    let now = service.now();
    let account = load_account(service, &session.account_id)?;
    let reauth = ReauthInput {
        password: input.current_password,
        code: input.code,
        recovery_code: input.recovery_code,
    };
    confirm_credentials(service, request, &account, &reauth, now, "password_changed")?;
    let new_hash = hash_password(input.new_password)?;
    let account_id = account.id.clone();
    service.store.with(|data| {
        if let Some(account) = find_by_id_mut(data, &account_id) {
            account.password_hash = Some(new_hash);
            account.updated_at = now;
        }
        data.auth
            .sessions
            .retain(|item| item.account_id != account_id);
        tokens::invalidate_for_account(&mut data.auth, &account_id);
        let key = throttle::throttle_key(&account.email);
        throttle::clear_failures(&mut data.auth, &key);
        Ok(())
    })
}

pub fn reset_request(
    service: &AccountService,
    request: &Request,
    email: &str,
) -> Result<(), ApiError> {
    if !service.auth.mail_configured() {
        return Err(ApiError::new(
            503,
            "mail_unavailable",
            "password reset email delivery is not configured",
        ));
    }
    let Ok(email) = normalize_account_email(email) else {
        return Ok(());
    };
    let now = service.now();
    let key = throttle::scoped_key("reset", &email);
    if hit_limit(service, &key, now)? {
        return Err(ApiError::too_many());
    }
    let issued = service.store.with(|data| {
        throttle::record_failure(&mut data.auth, &key, now);
        let Some(account_id) = find_by_email_mut(data, &email).map(|account| account.id.clone())
        else {
            return Ok(None);
        };
        let raw = tokens::issue_token(
            &mut data.auth,
            tokens::KIND_RESET,
            &account_id,
            &email,
            None,
            now,
        )?;
        audit::record(
            &mut data.auth,
            now,
            "password_reset_requested",
            Some(&account_id),
            "ok",
            None,
        );
        Ok(Some(raw))
    })?;
    let Some(raw) = issued else {
        return Ok(());
    };
    let link = service
        .auth
        .link_url(request, &format!("/reset?token={raw}"));
    let body = format!(
        "Reset your Hutch password by opening this link:\n\n{link}\n\nThis link expires in 1 hour and works once. If you did not ask for a reset, ignore this message."
    );
    mail::send_mail(&service.auth, &email, "Reset your Hutch password", &body)
}

pub fn reset_confirm(
    service: &AccountService,
    raw_token: &str,
    new_password: &str,
) -> Result<(), ApiError> {
    validate_password(new_password)?;
    let new_hash = hash_password(new_password)?;
    let now = service.now();
    service.store.with(|data| {
        let token = tokens::consume_token(&mut data.auth, tokens::KIND_RESET, raw_token, now)
            .ok_or_else(invalid_reset)?;
        let Some(account) = find_by_id_mut(data, &token.account_id) else {
            return Err(invalid_reset());
        };
        account.password_hash = Some(new_hash);
        account.email_verified = true;
        account.email_verified_at = Some(now);
        account.updated_at = now;
        let account_id = account.id.clone();
        let email = account.email.clone();
        let key = throttle::throttle_key(&email);
        throttle::clear_failures(&mut data.auth, &key);
        data.auth
            .sessions
            .retain(|session| session.account_id != account_id);
        tokens::invalidate_for_account(&mut data.auth, &account_id);
        audit::record(
            &mut data.auth,
            now,
            "password_reset_completed",
            Some(&account_id),
            "ok",
            None,
        );
        Ok(())
    })
}

pub fn request_verification(
    service: &AccountService,
    request: &Request,
    email: &str,
) -> Result<(), ApiError> {
    if !service.auth.mail_configured() {
        return Err(ApiError::new(
            503,
            "mail_unavailable",
            "email delivery is not configured",
        ));
    }
    let Ok(email) = normalize_account_email(email) else {
        return Ok(());
    };
    let now = service.now();
    let key = throttle::scoped_key("verify", &email);
    if hit_limit(service, &key, now)? {
        return Err(ApiError::too_many());
    }
    let issued = service.store.with(|data| {
        throttle::record_failure(&mut data.auth, &key, now);
        let Some(account) = find_by_email_mut(data, &email) else {
            return Ok(None);
        };
        if account.email_verified {
            return Ok(None);
        }
        let account_id = account.id.clone();
        let raw = tokens::issue_token(
            &mut data.auth,
            tokens::KIND_VERIFY,
            &account_id,
            &email,
            None,
            now,
        )?;
        audit::record(
            &mut data.auth,
            now,
            "email_verification_sent",
            Some(&account_id),
            "ok",
            None,
        );
        Ok(Some(raw))
    })?;
    let Some(raw) = issued else {
        return Ok(());
    };
    let link = service
        .auth
        .link_url(request, &format!("/verify?token={raw}"));
    let body = format!(
        "Confirm your Hutch account email by opening this link:\n\n{link}\n\nThis link expires in 24 hours and works once."
    );
    mail::send_mail(&service.auth, &email, "Verify your Hutch email", &body)
}

pub fn verify_email(service: &AccountService, raw_token: &str) -> Result<(), ApiError> {
    let now = service.now();
    service.store.with(|data| {
        let token = tokens::consume_token(&mut data.auth, tokens::KIND_VERIFY, raw_token, now)
            .ok_or_else(invalid_verification)?;
        let Some(account) = find_by_id_mut(data, &token.account_id) else {
            return Err(invalid_verification());
        };
        if throttle::normalize_email(&account.email) != throttle::normalize_email(&token.email) {
            return Err(invalid_verification());
        }
        account.email_verified = true;
        account.email_verified_at = Some(now);
        account.updated_at = now;
        let account_id = account.id.clone();
        audit::record(
            &mut data.auth,
            now,
            "email_verified",
            Some(&account_id),
            "ok",
            None,
        );
        Ok(())
    })
}

fn hit_limit(service: &AccountService, key: &str, now: u64) -> Result<bool, ApiError> {
    service
        .store
        .read(|data| throttle::lock_remaining(&data.auth, key, now) > 0)
}

fn invalid_reset() -> ApiError {
    ApiError::bad_request("the reset link is invalid or has expired")
}

fn invalid_verification() -> ApiError {
    ApiError::bad_request("the verification link is invalid or has expired")
}

fn load_account(
    service: &AccountService,
    account_id: &str,
) -> Result<crate::store::Account, ApiError> {
    service.store.read(|data| {
        data.accounts
            .iter()
            .find(|account| account.id == account_id)
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("the session is no longer valid"))
    })?
}
