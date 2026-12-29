//! Session management, reauthentication, password change/reset and email
//! verification. Sensitive operations require a recent password confirmation
//! recorded on the server-side session and stay bound to the owning account.

use serde_json::Value;

use crate::auth::model::SessionRecord;
use crate::auth::ops::{find_by_email_mut, find_by_id_mut, normalize_account_email};
use crate::auth::password::{dummy_verify, hash_password, validate_password, verify_password};
use crate::auth::{audit, mail, session, throttle, tokens};
use crate::error::ApiError;
use crate::server::AccountService;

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
    session: &SessionRecord,
    password: &str,
) -> Result<(), ApiError> {
    let now = service.now();
    let account = load_account(service, &session.account_id)?;
    let key = throttle::throttle_key(&account.email);
    let locked = service
        .store
        .read(|data| throttle::lock_remaining(&data.auth, &key, now))?;
    if locked > 0 {
        return Err(ApiError::new(
            429,
            "too_many_attempts",
            "too many attempts; try again later",
        ));
    }
    if !verify_password(account.password_hash.as_deref().unwrap_or(""), password) {
        if account.password_hash.is_none() {
            dummy_verify(password);
        }
        service.store.with(|data| {
            throttle::record_failure(&mut data.auth, &key, now);
            audit::record(
                &mut data.auth,
                now,
                "reauth",
                Some(&account.id),
                "denied",
                None,
            );
            Ok(())
        })?;
        return Err(ApiError::unauthorized("the password is incorrect"));
    }
    service.store.with(|data| {
        throttle::clear_failures(&mut data.auth, &key);
        audit::record(&mut data.auth, now, "reauth", Some(&account.id), "ok", None);
        Ok(())
    })?;
    session::mark_reauth(&service.store, &session.id, now)
}

pub fn list_sessions(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<Vec<Value>, ApiError> {
    session::list_for_account(
        &service.store,
        &session.account_id,
        Some(&session.id),
        service.now(),
    )
}

pub fn revoke_session(
    service: &AccountService,
    session: &SessionRecord,
    target_id: &str,
) -> Result<bool, ApiError> {
    let now = service.now();
    if target_id != session.id {
        require_reauth(session, now)?;
    }
    let removed = session::revoke_by_id(&service.store, &session.account_id, target_id)?;
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "session_revoked",
            Some(&session.account_id),
            if removed { "ok" } else { "not_found" },
            None,
        );
        Ok(())
    })?;
    Ok(removed)
}

pub fn logout_all(service: &AccountService, session: &SessionRecord) -> Result<usize, ApiError> {
    let now = service.now();
    require_reauth(session, now)?;
    let revoked = session::revoke_all_for_account(&service.store, &session.account_id)?;
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "logout_all",
            Some(&session.account_id),
            "ok",
            Some(&format!("revoked={revoked}")),
        );
        Ok(())
    })?;
    Ok(revoked)
}

pub fn change_password(
    service: &AccountService,
    session: &SessionRecord,
    current_password: &str,
    new_password: &str,
) -> Result<(), ApiError> {
    validate_password(new_password)?;
    let now = service.now();
    let account = load_account(service, &session.account_id)?;
    if !verify_password(
        account.password_hash.as_deref().unwrap_or(""),
        current_password,
    ) {
        return Err(ApiError::unauthorized("the current password is incorrect"));
    }
    let new_hash = hash_password(new_password)?;
    service.store.with(|data| {
        if let Some(account) = find_by_id_mut(data, &session.account_id) {
            account.password_hash = Some(new_hash);
            account.updated_at = now;
        }
        data.auth
            .sessions
            .retain(|item| item.account_id != session.account_id);
        data.auth
            .tokens
            .retain(|token| token.account_id != session.account_id);
        audit::record(
            &mut data.auth,
            now,
            "password_changed",
            Some(&session.account_id),
            "ok",
            None,
        );
        Ok(())
    })
}

pub fn reset_request(
    service: &AccountService,
    request: &crate::http::Request,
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
    let issued = service.store.with(|data| {
        let Some(account_id) = find_by_email_mut(data, &email).map(|account| account.id.clone())
        else {
            return Ok(None);
        };
        let raw =
            tokens::issue_token(&mut data.auth, tokens::KIND_RESET, &account_id, &email, now)?;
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
            .ok_or_else(|| ApiError::bad_request("the reset link is invalid or has expired"))?;
        let Some(account) = find_by_id_mut(data, &token.account_id) else {
            return Err(ApiError::bad_request(
                "the reset link is invalid or has expired",
            ));
        };
        account.password_hash = Some(new_hash);
        account.email_verified = true;
        account.email_verified_at = Some(now);
        account.updated_at = now;
        let account_id = account.id.clone();
        let key = throttle::throttle_key(&account.email);
        throttle::clear_failures(&mut data.auth, &key);
        data.auth
            .sessions
            .retain(|session| session.account_id != account_id);
        data.auth
            .tokens
            .retain(|token| token.account_id != account_id);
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

pub fn verify_email(service: &AccountService, raw_token: &str) -> Result<(), ApiError> {
    let now = service.now();
    service.store.with(|data| {
        let token = tokens::consume_token(&mut data.auth, tokens::KIND_VERIFY, raw_token, now)
            .ok_or_else(|| {
                ApiError::bad_request("the verification link is invalid or has expired")
            })?;
        let Some(account) = find_by_id_mut(data, &token.account_id) else {
            return Err(ApiError::bad_request(
                "the verification link is invalid or has expired",
            ));
        };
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

pub fn send_verification(
    service: &AccountService,
    request: &crate::http::Request,
    session: &SessionRecord,
) -> Result<(), ApiError> {
    if !service.auth.mail_configured() {
        return Err(ApiError::new(
            503,
            "mail_unavailable",
            "email delivery is not configured",
        ));
    }
    let account = load_account(service, &session.account_id)?;
    if account.email_verified {
        return Err(ApiError::conflict(
            "already_verified",
            "this email address is already verified",
        ));
    }
    let now = service.now();
    super::ops::send_verification_mail(service, request, &account.id, &account.email, now)
}

pub fn rotate_account_token(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<String, ApiError> {
    let now = service.now();
    require_reauth(session, now)?;
    let token = crate::store::random_token("hat", 32)?;
    let hash = crate::store::sha256_hex(token.as_bytes());
    service.store.with(|data| {
        let Some(account) = find_by_id_mut(data, &session.account_id) else {
            return Err(ApiError::unauthorized("the session is no longer valid"));
        };
        account.token_hash = hash;
        account.updated_at = now;
        audit::record(
            &mut data.auth,
            now,
            "account_token_rotated",
            Some(&session.account_id),
            "ok",
            None,
        );
        Ok(())
    })?;
    Ok(token)
}

pub fn account_audit(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<Vec<Value>, ApiError> {
    service.store.read(|data| {
        Ok(audit::recent(&data.auth, 2000)
            .into_iter()
            .filter(|event| {
                event.get("account_id").and_then(Value::as_str) == Some(session.account_id.as_str())
            })
            .take(200)
            .collect())
    })?
}

fn load_account(
    service: &AccountService,
    account_id: &str,
) -> Result<crate::store::Account, ApiError> {
    service.store.read(|data| {
        let account = data
            .accounts
            .iter()
            .find(|account| account.id == account_id)
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("the session is no longer valid"))?;
        Ok(account)
    })?
}
