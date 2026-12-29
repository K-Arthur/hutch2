//! Account registration. The response is always generic: an address that is
//! already registered receives the same status and body as a new one, and the
//! existing account owner gets a notification email instead of a new account.

use crate::auth::ops::{find_by_email, normalize_account_email};
use crate::auth::password::{hash_password, validate_password};
use crate::auth::{audit, mail, tokens};
use crate::error::ApiError;
use crate::http::Request;
use crate::server::AccountService;
use crate::store::new_account_with_password;

pub struct SignupOutcome {
    pub verification_sent: bool,
}

pub fn signup(
    service: &AccountService,
    request: &Request,
    email: &str,
    password: &str,
) -> Result<SignupOutcome, ApiError> {
    let email = normalize_account_email(email)?;
    validate_password(password)?;
    if service.auth.require_email_verification && !service.auth.mail_configured() {
        return Err(ApiError::new(
            503,
            "mail_unavailable",
            "email verification is required but email delivery is not configured",
        ));
    }
    // Hash before the existence check so both paths pay the same Argon2 cost.
    let hash = hash_password(password)?;
    let now = service.now();
    let created = create_or_notify(service, &email, hash, now)?;
    let sent = deliver_signup_mail(service, request, &email, created.as_deref(), now)?;
    Ok(SignupOutcome {
        verification_sent: sent,
    })
}

fn create_or_notify(
    service: &AccountService,
    email: &str,
    password_hash: String,
    now: u64,
) -> Result<Option<String>, ApiError> {
    let mut created = None;
    service.store.with(|data| {
        if let Some(existing_id) = find_by_email(data, email).map(|account| account.id.clone()) {
            audit::record(
                &mut data.auth,
                now,
                "signup_duplicate",
                Some(&existing_id),
                "noop",
                None,
            );
            return Ok(());
        }
        let (account, _legacy_token) = new_account_with_password(email, Some(password_hash), now)?;
        let account_id = account.id.clone();
        data.accounts.push(account);
        audit::record(&mut data.auth, now, "signup", Some(&account_id), "ok", None);
        created = Some(account_id);
        Ok(())
    })?;
    Ok(created)
}

fn deliver_signup_mail(
    service: &AccountService,
    request: &Request,
    email: &str,
    created: Option<&str>,
    now: u64,
) -> Result<bool, ApiError> {
    if !service.auth.mail_configured() {
        return Ok(false);
    }
    match created {
        Some(account_id) => send_verification_link(service, request, account_id, email, now),
        None => notify_existing(service, request, email, now),
    }
}

fn send_verification_link(
    service: &AccountService,
    request: &Request,
    account_id: &str,
    email: &str,
    now: u64,
) -> Result<bool, ApiError> {
    let raw = service.store.with(|data| {
        tokens::issue_token(
            &mut data.auth,
            tokens::KIND_VERIFY,
            account_id,
            email,
            None,
            now,
        )
    })?;
    let link = service
        .auth
        .link_url(request, &format!("/verify?token={raw}"));
    let body = format!(
        "Confirm your Hutch account email by opening this link:\n\n{link}\n\nThis link expires in 24 hours and works once."
    );
    let sent = mail::send_mail(&service.auth, email, "Verify your Hutch email", &body);
    record_mail(
        service,
        now,
        account_id,
        "email_verification_sent",
        sent.is_ok(),
    )?;
    sent?;
    Ok(true)
}

fn notify_existing(
    service: &AccountService,
    request: &Request,
    email: &str,
    now: u64,
) -> Result<bool, ApiError> {
    let link = service.auth.link_url(request, "/signin");
    let body = format!(
        "Someone asked to create a Hutch account with this email address. If that was you, sign in (or reset your password) at:\n\n{link}\n\nIf it was not you, ignore this message."
    );
    let sent = mail::send_mail(
        &service.auth,
        email,
        "A Hutch account already exists",
        &body,
    );
    let account_id = service
        .store
        .read(|data| find_by_email(data, email).map(|account| account.id.clone()))?;
    record_mail(
        service,
        now,
        account_id.as_deref().unwrap_or("unknown"),
        "signup_existing_notified",
        sent.is_ok(),
    )?;
    sent?;
    Ok(true)
}

fn record_mail(
    service: &AccountService,
    now: u64,
    account_id: &str,
    event: &str,
    ok: bool,
) -> Result<(), ApiError> {
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            event,
            Some(account_id),
            if ok { "ok" } else { "failed" },
            None,
        );
        Ok(())
    })
}
