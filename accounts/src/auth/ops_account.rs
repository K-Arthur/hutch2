//! Account lifecycle security operations: verified email change, account
//! deletion with credential confirmation, and household device management.
//! Both email change and deletion require a recent reauthentication (and MFA
//! factor when enabled), revoke every session and invalidate all one-time
//! tokens on completion.

use crate::auth::model::SessionRecord;
use crate::auth::ops::{find_by_email_mut, find_by_id_mut, normalize_account_email};
use crate::auth::ops_manage::{ReauthInput, confirm_credentials, require_reauth};
use crate::auth::{audit, mail, throttle, tokens};
use crate::error::ApiError;
use crate::http::Request;
use crate::server::AccountService;
use crate::store::{Account, Device, PendingEmail, StoreData};

pub fn email_change_request(
    service: &AccountService,
    request: &Request,
    session: &SessionRecord,
    new_email: &str,
) -> Result<(), ApiError> {
    if !service.auth.mail_configured() {
        return Err(ApiError::new(
            503,
            "mail_unavailable",
            "email change needs a configured mail transport",
        ));
    }
    let new_email = normalize_account_email(new_email)?;
    let now = service.now();
    require_reauth(session, now)?;
    let account = load_account(service, &session.account_id)?;
    if throttle::normalize_email(&account.email) == new_email {
        return Err(ApiError::bad_request(
            "the new email address must be different from the current one",
        ));
    }
    let old_email = account.email.clone();
    let token = prepare_email_change(service, session, &old_email, &new_email, now)?;
    send_email_change_messages(
        service, request, session, &old_email, &new_email, &token, now,
    )
}

fn prepare_email_change(
    service: &AccountService,
    session: &SessionRecord,
    old_email: &str,
    new_email: &str,
    now: u64,
) -> Result<String, ApiError> {
    let key = throttle::scoped_key("email_change", new_email);
    if service
        .store
        .read(|data| throttle::lock_remaining(&data.auth, &key, now) > 0)?
    {
        return Err(ApiError::too_many());
    }
    service.store.with(|data| {
        throttle::record_failure(&mut data.auth, &key, now);
        if find_by_email_mut(data, new_email).is_some() {
            return Err(ApiError::conflict(
                "email_taken",
                "that email address is already in use",
            ));
        }
        let account = find_by_id_mut(data, &session.account_id)
            .ok_or_else(|| ApiError::unauthorized("the session is no longer valid"))?;
        account.pending_email = Some(PendingEmail {
            address: new_email.to_string(),
            requested_at: now,
        });
        account.updated_at = now;
        let account_id = account.id.clone();
        let raw = tokens::issue_token(
            &mut data.auth,
            tokens::KIND_CHANGE_EMAIL,
            &account_id,
            old_email,
            Some(new_email),
            now,
        )?;
        audit::record(
            &mut data.auth,
            now,
            "email_change_requested",
            Some(&account_id),
            "ok",
            None,
        );
        Ok(raw)
    })
}

fn send_email_change_messages(
    service: &AccountService,
    request: &Request,
    session: &SessionRecord,
    old_email: &str,
    new_email: &str,
    token: &str,
    now: u64,
) -> Result<(), ApiError> {
    let link = service
        .auth
        .link_url(request, &format!("/verify-email?token={token}"));
    let body = format!(
        "Confirm your new Hutch account email by opening this link:\n\n{link}\n\nThis link expires in 24 hours and works once. Your old address stays active until you confirm."
    );
    if let Err(error) = mail::send_mail(
        &service.auth,
        new_email,
        "Confirm your new Hutch email",
        &body,
    ) {
        record_mail_failure(service, now, &session.account_id, "email_change_sent");
        return Err(error);
    }
    let notice = format!(
        "Your Hutch account email is being changed to {new_email}. If you did not ask for this, sign in and review your sessions and password now."
    );
    let sent = mail::send_mail(
        &service.auth,
        old_email,
        "Hutch email change requested",
        &notice,
    );
    let outcome = if sent.is_ok() { "ok" } else { "failed" };
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "email_change_notice_sent",
            Some(&session.account_id),
            outcome,
            None,
        );
        Ok(())
    })?;
    Ok(())
}

pub struct EmailChangeDone {
    pub old_email: String,
    pub new_email: String,
}

pub fn confirm_email_change(
    service: &AccountService,
    raw_token: &str,
) -> Result<EmailChangeDone, ApiError> {
    let now = service.now();
    service
        .store
        .with(|data| apply_email_change(data, raw_token, now))
}

fn apply_email_change(
    data: &mut StoreData,
    raw_token: &str,
    now: u64,
) -> Result<EmailChangeDone, ApiError> {
    let token = tokens::consume_token(&mut data.auth, tokens::KIND_CHANGE_EMAIL, raw_token, now)
        .ok_or_else(invalid_link)?;
    let new_email = token.pending_email.clone().ok_or_else(invalid_link)?;
    if find_by_email_mut(data, &new_email).is_some() {
        return Err(ApiError::conflict(
            "email_taken",
            "that email address is already in use",
        ));
    }
    let account = find_by_id_mut(data, &token.account_id).ok_or_else(invalid_link)?;
    let matches = account.pending_email.as_ref().is_some_and(|pending| {
        throttle::normalize_email(&pending.address) == throttle::normalize_email(&new_email)
    });
    if !matches
        || throttle::normalize_email(&account.email) != throttle::normalize_email(&token.email)
    {
        return Err(invalid_link());
    }
    let old_email = account.email.clone();
    account.email = new_email.clone();
    account.email_verified = true;
    account.email_verified_at = Some(now);
    account.pending_email = None;
    account.updated_at = now;
    let account_id = account.id.clone();
    data.auth
        .sessions
        .retain(|item| item.account_id != account_id);
    tokens::invalidate_for_account(&mut data.auth, &account_id);
    audit::record(
        &mut data.auth,
        now,
        "email_changed",
        Some(&account_id),
        "ok",
        None,
    );
    Ok(EmailChangeDone {
        old_email,
        new_email,
    })
}

pub fn send_email_changed_notice(service: &AccountService, old_email: &str, new_email: &str) {
    let body = format!(
        "Your Hutch account email was changed to {new_email}. All sessions were signed out. If you did not do this, reset your password immediately."
    );
    let _ = mail::send_mail(
        &service.auth,
        old_email,
        "Your Hutch email was changed",
        &body,
    );
}

pub fn delete_account(
    service: &AccountService,
    request: &Request,
    session: &SessionRecord,
    input: &ReauthInput<'_>,
    confirmation: &str,
) -> Result<(), ApiError> {
    let now = service.now();
    let account = load_account(service, &session.account_id)?;
    if !confirmation.trim().eq_ignore_ascii_case(&account.email) {
        return Err(ApiError::bad_request(
            "type your email address exactly to confirm deletion",
        ));
    }
    confirm_credentials(service, request, &account, input, now, "account_deleted")?;
    let email_key = throttle::throttle_key(&account.email);
    let account_id = account.id.clone();
    service.store.with(|data| {
        data.accounts.retain(|item| item.id != account_id);
        data.auth
            .sessions
            .retain(|item| item.account_id != account_id);
        data.auth.mfa.remove(&account_id);
        data.auth
            .mfa_challenges
            .retain(|item| item.account_id != account_id);
        data.auth.login_attempts.remove(&email_key);
        data.auth
            .login_attempts
            .remove(&format!("mfa:{account_id}"));
        tokens::invalidate_for_account(&mut data.auth, &account_id);
        data.sync_blobs.remove(&account_id);
        audit::record(
            &mut data.auth,
            now,
            "account_erased",
            Some(&account_id),
            "ok",
            None,
        );
        Ok(())
    })
}

pub fn list_devices(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<Vec<Device>, ApiError> {
    service.store.read(|data| {
        data.accounts
            .iter()
            .find(|account| account.id == session.account_id)
            .map(|account| account.devices.clone())
            .ok_or_else(|| ApiError::unauthorized("the session is no longer valid"))
    })?
}

pub fn remove_device(
    service: &AccountService,
    session: &SessionRecord,
    device_id: &str,
) -> Result<bool, ApiError> {
    let now = service.now();
    require_reauth(session, now)?;
    service.store.with(|data| {
        let account = find_by_id_mut(data, &session.account_id)
            .ok_or_else(|| ApiError::unauthorized("the session is no longer valid"))?;
        let removed = crate::store::remove_device(account, device_id);
        account.updated_at = now;
        audit::record(
            &mut data.auth,
            now,
            "device_removed",
            Some(&session.account_id),
            if removed { "ok" } else { "not_found" },
            None,
        );
        Ok(removed)
    })
}

pub fn load_account_public(
    service: &AccountService,
    account_id: &str,
) -> Result<Account, ApiError> {
    load_account(service, account_id)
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

fn invalid_link() -> ApiError {
    ApiError::bad_request("the email change link is invalid or has expired")
}

fn record_mail_failure(service: &AccountService, now: u64, account_id: &str, event: &str) {
    let _ = service.store.with(|data| {
        audit::record(&mut data.auth, now, event, Some(account_id), "failed", None);
        Ok(())
    });
}
