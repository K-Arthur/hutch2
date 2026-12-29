//! Sign-up, sign-in and session refresh operations. Passwords are verified with
//! Argon2id; unknown emails pay the same verification cost; throttling uses a
//! normalized email hash so no account-enumeration signal is added here.

use crate::auth::cookies::ACCESS_COOKIE;
use crate::auth::model::SessionRecord;
use crate::auth::password::{dummy_verify, hash_password, validate_password, verify_password};
use crate::auth::session::{self, Issued, Rotation};
use crate::auth::{audit, mail, throttle, tokens};
use crate::error::ApiError;
use crate::server::AccountService;
use crate::store::{Account, StoreData, new_account_with_password};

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

pub struct Signup {
    pub account_id: String,
    pub email: String,
    pub cookies: Option<SessionCookies>,
    pub verification_sent: bool,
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

pub fn signup(
    service: &AccountService,
    request: &crate::http::Request,
    email: &str,
    password: &str,
    label: &str,
) -> Result<Signup, ApiError> {
    let email = normalize_account_email(email)?;
    validate_password(password)?;
    if service.auth.require_email_verification && !service.auth.mail_configured() {
        return Err(ApiError::new(
            503,
            "mail_unavailable",
            "email verification is required but email delivery is not configured",
        ));
    }
    let hash = hash_password(password)?;
    let now = service.now();
    let created = create_account(service, &email, hash, now)?;
    let verification_sent = if service.auth.mail_configured() {
        match send_verification_mail(service, request, &created.id, &email, now) {
            Ok(()) => true,
            Err(error) if service.auth.require_email_verification => return Err(error),
            Err(_) => false,
        }
    } else {
        false
    };
    let cookies = if service.auth.require_email_verification {
        None
    } else {
        Some(issue_session(service, &created.id, label, now)?)
    };
    Ok(Signup {
        account_id: created.id.clone(),
        email,
        cookies,
        verification_sent,
    })
}

fn create_account(
    service: &AccountService,
    email: &str,
    password_hash: String,
    now: u64,
) -> Result<Account, ApiError> {
    let mut created = None;
    service.store.with(|data| {
        if find_by_email(data, email).is_some() {
            return Err(ApiError::conflict(
                "email_taken",
                "an account with this email already exists; sign in instead",
            ));
        }
        let (account, _legacy_token) = new_account_with_password(email, Some(password_hash), now)?;
        let account_id = account.id.clone();
        data.accounts.push(account.clone());
        audit::record(&mut data.auth, now, "signup", Some(&account_id), "ok", None);
        created = Some(account);
        Ok(())
    })?;
    created.ok_or_else(|| ApiError::internal("the account could not be created"))
}

pub(super) fn send_verification_mail(
    service: &AccountService,
    request: &crate::http::Request,
    account_id: &str,
    email: &str,
    now: u64,
) -> Result<(), ApiError> {
    if !service.auth.mail_configured() {
        return Err(ApiError::new(
            503,
            "mail_unavailable",
            "email delivery is not configured on this service",
        ));
    }
    let raw = service.store.with(|data| {
        tokens::issue_token(&mut data.auth, tokens::KIND_VERIFY, account_id, email, now)
    })?;
    let link = service
        .auth
        .link_url(request, &format!("/verify?token={raw}"));
    let body = format!(
        "Confirm your Hutch account email by opening this link:\n\n{link}\n\nThis link expires in 24 hours and works once."
    );
    let sent = mail::send_mail(&service.auth, email, "Verify your Hutch email", &body);
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "email_verification_sent",
            Some(account_id),
            if sent.is_ok() { "ok" } else { "failed" },
            None,
        );
        Ok(())
    })?;
    sent
}

pub fn signin(
    service: &AccountService,
    email: &str,
    password: &str,
    label: &str,
) -> Result<SessionCookies, ApiError> {
    let email = throttle::normalize_email(email);
    let key = throttle::throttle_key(&email);
    let now = service.now();
    let locked = service
        .store
        .read(|data| throttle::lock_remaining(&data.auth, &key, now))?;
    if locked > 0 {
        return Err(ApiError::new(
            429,
            "too_many_attempts",
            "too many sign-in attempts; try again later",
        ));
    }
    let candidate = service.store.read(|data| {
        find_by_email(data, &email).map(|account| {
            (
                account.id.clone(),
                account.email.clone(),
                account.password_hash.clone(),
                account.email_verified,
            )
        })
    })?;
    let verified = verify_candidate(&candidate, password);
    if !verified {
        record_failed_signin(service, &key, &candidate, now)?;
        return Err(ApiError::unauthorized("the email or password is incorrect"));
    }
    let (account_id, _, _, email_verified) = candidate.expect("verified candidate");
    if service.auth.require_email_verification && !email_verified {
        return Err(ApiError::forbidden(
            "email_verification_required",
            "verify your email address before signing in",
        ));
    }
    service.store.with(|data| {
        throttle::clear_failures(&mut data.auth, &key);
        audit::record(&mut data.auth, now, "signin", Some(&account_id), "ok", None);
        Ok(())
    })?;
    let issued = session::create(&service.store, &account_id, label, now)?;
    Ok(issued.into())
}

fn verify_candidate(
    candidate: &Option<(String, String, Option<String>, bool)>,
    password: &str,
) -> bool {
    match candidate {
        Some((_, _, Some(hash), _)) => verify_password(hash, password),
        _ => {
            dummy_verify(password);
            false
        }
    }
}

fn record_failed_signin(
    service: &AccountService,
    key: &str,
    candidate: &Option<(String, String, Option<String>, bool)>,
    now: u64,
) -> Result<(), ApiError> {
    let account_id = candidate.as_ref().map(|(id, _, _, _)| id.clone());
    service.store.with(|data| {
        let locked_until = throttle::record_failure(&mut data.auth, key, now);
        audit::record(
            &mut data.auth,
            now,
            "signin",
            account_id.as_deref(),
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

pub fn refresh(service: &AccountService, raw_refresh: &str) -> Result<SessionCookies, ApiError> {
    let now = service.now();
    match session::rotate(&service.store, raw_refresh, now)? {
        Rotation::Rotated(issued) => Ok((*issued).into()),
        Rotation::ReuseRevoked | Rotation::Invalid => Err(ApiError::unauthorized(
            "the session is invalid or has expired; sign in again",
        )),
    }
}

pub fn issue_session(
    service: &AccountService,
    account_id: &str,
    label: &str,
    now: u64,
) -> Result<SessionCookies, ApiError> {
    Ok(session::create(&service.store, account_id, label, now)?.into())
}

pub fn signout(
    service: &AccountService,
    session_id: &str,
    account_id: &str,
) -> Result<(), ApiError> {
    let now = service.now();
    let removed = session::revoke_by_id(&service.store, account_id, session_id)?;
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "signout",
            Some(account_id),
            if removed { "ok" } else { "not_found" },
            None,
        );
        Ok(())
    })
}

pub fn session_from_access_request(
    service: &AccountService,
    request: &crate::http::Request,
) -> Result<Option<SessionRecord>, ApiError> {
    let Some(token) = crate::auth::cookies::cookie_value(request, ACCESS_COOKIE) else {
        return Ok(None);
    };
    session::find_by_access(&service.store, &token, service.now())
}
