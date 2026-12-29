//! Session resolution and account page rendering helpers shared by the web
//! routes. An expired access cookie is refreshed from the refresh cookie when
//! possible; otherwise the caller receives a redirect to sign in.

use crate::auth::audit;
use crate::auth::cookies::{ACCESS_COOKIE, REFRESH_COOKIE, cookie_value};
use crate::auth::model::{AuthAudit, SessionRecord, SessionSummary};
use crate::auth::ops::{self, SessionCookies};
use crate::auth_pages_account::AccountPageData;
use crate::error::ApiError;
use crate::http::{Request, Response};
use crate::server::AccountService;
use crate::store::{Account, Device};

#[derive(Default)]
pub struct PageExtras {
    pub notice: Option<String>,
    pub error: Option<String>,
    pub enrollment: Option<(String, String)>,
    pub recovery_codes: Option<Vec<String>>,
    pub account_token: Option<String>,
}

pub struct ActiveSession {
    pub session: SessionRecord,
    pub refreshed: Option<SessionCookies>,
}

pub enum WebSessionState {
    Active(Box<ActiveSession>),
    Redirect(Box<Response>),
}

pub fn web_session(
    service: &AccountService,
    request: &Request,
) -> Result<WebSessionState, ApiError> {
    match crate::auth_routes::require_session(service, request) {
        Ok(session) => Ok(WebSessionState::Active(Box::new(ActiveSession {
            session,
            refreshed: None,
        }))),
        Err(error) if error.code == "session_expired" || error.code == "sign_in_required" => {
            try_refresh_redirect(service, request)
        }
        Err(error) => Err(error),
    }
}

fn try_refresh_redirect(
    service: &AccountService,
    request: &Request,
) -> Result<WebSessionState, ApiError> {
    let Some(raw) = cookie_value(request, REFRESH_COOKIE) else {
        let expired = cookie_value(request, ACCESS_COOKIE).is_some();
        return Ok(WebSessionState::Redirect(Box::new(redirect_to(
            service, request, expired,
        ))));
    };
    match ops::refresh(service, &raw)? {
        ops::RefreshOutcome::Refreshed(cookies) => {
            Ok(WebSessionState::Active(Box::new(ActiveSession {
                session: cookies.session.clone(),
                refreshed: Some(*cookies),
            })))
        }
        ops::RefreshOutcome::Stale | ops::RefreshOutcome::Invalid => {
            let mut response = Response::redirect(303, "/signin?expired=1".to_string());
            crate::auth_routes::clear_all_cookies(&mut response, service);
            Ok(WebSessionState::Redirect(Box::new(response)))
        }
    }
}

fn redirect_to(service: &AccountService, request: &Request, expired: bool) -> Response {
    let target = if expired {
        "/signin?expired=1"
    } else {
        "/signin"
    };
    let mut response = Response::redirect(303, target.to_string());
    if cookie_value(request, REFRESH_COOKIE).is_some()
        || cookie_value(request, ACCESS_COOKIE).is_some()
    {
        crate::auth_routes::clear_all_cookies(&mut response, service);
    }
    response
}

pub fn request_notice(request: &Request) -> Option<String> {
    let pairs = crate::html::form_pairs(&request.query, "");
    let key = pairs
        .iter()
        .find(|(name, _)| name == "notice")
        .map(|(_, value)| value.as_str())?;
    notice_for(key).map(str::to_string)
}

pub fn notice_for(key: &str) -> Option<&'static str> {
    match key {
        "reauth" => Some("Confirmed. Sensitive actions are unlocked for 5 minutes."),
        "mfa_disabled" => Some("Two-step verification is off."),
        "codes_rotated" => Some("New recovery codes were generated. Old codes no longer work."),
        "session_revoked" => Some("That session was signed out."),
        "sessions_revoked" => Some("Every other session was signed out."),
        "email_change_sent" => Some("Check the new address for a confirmation link."),
        "device_removed" => Some("The device was removed from the household."),
        "token_rotated" => Some("The desktop and daemon token was replaced."),
        _ => None,
    }
}

struct PageState {
    account: Account,
    entitlement_json: String,
    mfa_enabled: bool,
    recovery_remaining: usize,
    sessions: Vec<SessionSummary>,
    devices: Vec<Device>,
    audit: Vec<AuthAudit>,
    reauth_recent: bool,
}

fn load_state(service: &AccountService, session: &SessionRecord) -> Result<PageState, ApiError> {
    let now = service.now();
    let state = service.store.read(|data| {
        let account = data
            .accounts
            .iter()
            .find(|account| account.id == session.account_id)
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("the account no longer exists"))?;
        let entitlement = crate::entitlement::compute(&account, now);
        let entitlement_json =
            serde_json::to_string(&entitlement).unwrap_or_else(|_| "{}".to_string());
        let mfa = data.auth.mfa.get(&session.account_id);
        let mfa_enabled = mfa.is_some_and(|record| record.confirmed);
        let recovery_remaining = mfa
            .map(|record| {
                record
                    .recovery_codes
                    .iter()
                    .filter(|code| code.used_at.is_none())
                    .count()
            })
            .unwrap_or(0);
        let mut sessions: Vec<SessionSummary> = data
            .auth
            .sessions
            .iter()
            .filter(|item| item.account_id == session.account_id && item.absolute_expires_at > now)
            .map(|item| item.summary(Some(&session.id)))
            .collect();
        sessions.sort_by_key(|item| std::cmp::Reverse(item.created_at));
        let audit = audit::recent_for(&data.auth, &session.account_id, 25);
        Ok(PageState {
            devices: account.devices.clone(),
            account,
            entitlement_json,
            mfa_enabled,
            recovery_remaining,
            sessions,
            audit,
            reauth_recent: crate::auth::session::reauth_recent(session, now),
        })
    })??;
    Ok(state)
}

pub fn render_account(
    service: &AccountService,
    session: &SessionRecord,
    refreshed: Option<SessionCookies>,
    extras: PageExtras,
) -> Result<Response, ApiError> {
    let state = load_state(service, session)?;
    let data = AccountPageData {
        email: &state.account.email,
        verified: state.account.email_verified,
        pending_email: state
            .account
            .pending_email
            .as_ref()
            .map(|pending| pending.address.as_str()),
        entitlement_json: &state.entitlement_json,
        csrf: &session.csrf_token,
        reauth_recent: state.reauth_recent,
        mfa_enabled: state.mfa_enabled,
        recovery_remaining: state.recovery_remaining,
        enrollment: extras
            .enrollment
            .as_ref()
            .map(|(secret, uri)| (secret.as_str(), uri.as_str())),
        recovery_codes: extras.recovery_codes.as_deref(),
        account_token: extras.account_token.as_deref(),
        sessions: &state.sessions,
        devices: &state.devices,
        audit: &state.audit,
        notice: extras.notice.as_deref(),
        error: extras.error.as_deref(),
    };
    let html = crate::auth_pages_account::account_page(&data);
    let mut response = Response::html(200, html);
    if let Some(cookies) = refreshed {
        crate::auth_routes::add_session_cookies(&mut response, service, &cookies);
    }
    Ok(response)
}

pub fn web_error(error: ApiError) -> Response {
    Response::html(
        error.status,
        crate::auth_pages::message_page("Something went wrong", &error.message),
    )
}
