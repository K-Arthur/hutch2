//! Shared JSON route plumbing for `/v1/auth/*`: dispatch, session and CSRF
//! checks, cookie helpers and label sanitization. Cookie-authenticated
//! mutations require a per-session CSRF token and a matching Origin/Referer
//! when the browser sends one.

use serde_json::{Value, json};

use crate::auth::cookies::{self, ACCESS_COOKIE, CSRF_FIELD, CSRF_HEADER, REFRESH_COOKIE};
use crate::auth::encoding::constant_time_eq;
use crate::auth::model::SessionRecord;
use crate::auth::ops::{self, SessionCookies};
use crate::auth::session;
use crate::error::ApiError;
use crate::http::{Request, Response};
use crate::server::AccountService;

pub fn route(service: &AccountService, request: &Request) -> Option<Response> {
    let parts: Vec<&str> = request
        .path
        .trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() < 3 || parts[0] != "v1" || parts[1] != "auth" {
        return None;
    }
    Some(dispatch(service, request, &parts[2..]))
}

fn dispatch(service: &AccountService, request: &Request, rest: &[&str]) -> Response {
    use crate::auth_routes_core as core;
    use crate::auth_routes_security as security;
    let result = match (request.method.as_str(), rest) {
        ("POST", ["signup"]) => core::signup(service, request),
        ("POST", ["signin"]) => core::signin(service, request),
        ("POST", ["mfa", "verify"]) => core::mfa_verify(service, request),
        ("POST", ["refresh"]) => core::refresh(service, request),
        ("POST", ["signout"]) => core::signout(service, request),
        ("POST", ["logout-all"]) => core::logout_all(service, request),
        ("POST", ["sessions", "revoke-others"]) => core::revoke_others(service, request),
        ("POST", ["reauth"]) => core::reauth(service, request),
        ("GET", ["sessions"]) => core::list_sessions(service, request),
        ("DELETE", ["sessions", id]) => core::revoke_session(service, request, id),
        ("POST", ["password", "change"]) => core::change_password(service, request),
        ("POST", ["password", "reset", "request"]) => core::reset_request(service, request),
        ("POST", ["password", "reset", "confirm"]) => core::reset_confirm(service, request),
        ("POST", ["email", "verify", "request"]) => core::verify_request(service, request),
        ("POST", ["email", "verify"]) => core::verify_confirm(service, request),
        ("POST", ["email", "change"]) => security::email_change(service, request),
        ("POST", ["email", "change", "confirm"]) => {
            security::email_change_confirm(service, request)
        }
        ("POST", ["mfa", "enroll"]) => security::mfa_enroll(service, request),
        ("POST", ["mfa", "confirm"]) => security::mfa_confirm(service, request),
        ("POST", ["mfa", "disable"]) => security::mfa_disable(service, request),
        ("POST", ["mfa", "recovery-codes"]) => security::mfa_regenerate(service, request),
        ("GET", ["mfa"]) => security::mfa_status(service, request),
        ("POST", ["account", "delete"]) => security::account_delete(service, request),
        ("GET", ["devices"]) => security::devices(service, request),
        ("DELETE", ["devices", id]) => security::device_delete(service, request, id),
        ("POST", ["account-token", "rotate"]) => security::rotate_token(service, request),
        ("GET", ["audit"]) => security::audit(service, request),
        _ => return Response::text(404, "not found\n"),
    };
    result.unwrap_or_else(error_response)
}

pub(crate) fn json_body(request: &Request) -> Result<Value, ApiError> {
    serde_json::from_slice(&request.body)
        .map_err(|_| ApiError::bad_request("the body must be JSON"))
}

pub(crate) fn json_body_or_empty(request: &Request) -> Result<Value, ApiError> {
    if request.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    json_body(request)
}

pub(crate) fn body_str<'a>(body: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    body.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request(format!("{name} is required")))
}

pub(crate) fn optional_str<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn error_response(error: ApiError) -> Response {
    Response::json(error.status, error.to_json())
}

pub(crate) fn require_session(
    service: &AccountService,
    request: &Request,
) -> Result<SessionRecord, ApiError> {
    match ops::session_from_access_request(service, request)? {
        Some(session) => Ok(session),
        None if cookies::cookie_value(request, ACCESS_COOKIE).is_some() => Err(ApiError::new(
            401,
            "session_expired",
            "your session has expired; sign in again",
        )),
        None => Err(ApiError::new(401, "sign_in_required", "sign in required")),
    }
}

/// Verify Origin/Referer and the per-session CSRF token for cookie-auth
/// mutations. The token comes from `X-CSRF-Token` or a form field.
pub(crate) fn require_csrf(
    service: &AccountService,
    request: &Request,
    session: &SessionRecord,
) -> Result<(), ApiError> {
    service.auth.check_origin(request)?;
    let candidate = request
        .header(CSRF_HEADER)
        .map(str::to_string)
        .or_else(|| form_value(request, CSRF_FIELD));
    let Some(candidate) = candidate else {
        return Err(csrf_error());
    };
    if !constant_time_eq(candidate.as_bytes(), session.csrf_token.as_bytes()) {
        return Err(csrf_error());
    }
    Ok(())
}

pub(crate) fn csrf_error() -> ApiError {
    ApiError::forbidden(
        "csrf_failed",
        "the request could not be verified; reload the page and try again",
    )
}

pub(crate) fn form_value(request: &Request, name: &str) -> Option<String> {
    let pairs = crate::html::form_pairs(&request.query, &request.body_text());
    pairs
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

pub(crate) fn request_label(request: &Request, explicit: Option<&str>) -> String {
    if let Some(label) = explicit.map(str::trim).filter(|label| !label.is_empty()) {
        return label
            .chars()
            .filter(|ch| !ch.is_control())
            .take(80)
            .collect();
    }
    let agent = request.header("user-agent").unwrap_or("");
    let cleaned: String = agent
        .chars()
        .filter(|ch| !ch.is_control())
        .take(80)
        .collect();
    if cleaned.trim().is_empty() {
        "unknown client".to_string()
    } else {
        cleaned.trim().to_string()
    }
}

pub(crate) fn session_response(
    service: &AccountService,
    cookies: SessionCookies,
    status: u16,
) -> Response {
    let payload = session_json(&cookies);
    let mut response = Response::json(status, payload.to_string());
    add_session_cookies(&mut response, service, &cookies);
    response
}

pub(crate) fn session_json(cookies: &SessionCookies) -> Value {
    json!({
        "account_id": cookies.session.account_id,
        "session_id": cookies.session.id,
        "csrf_token": cookies.csrf,
        "access_expires_at": cookies.session.access_expires_at,
        "refresh_expires_at": cookies.session.refresh_expires_at,
    })
}

pub(crate) fn add_session_cookies(
    response: &mut Response,
    service: &AccountService,
    cookies: &SessionCookies,
) {
    let secure = service.auth.secure_cookie();
    response.headers.push(cookies::access_cookie(
        &cookies.access,
        session::ACCESS_TTL_SECONDS,
        secure,
    ));
    response.headers.push(cookies::refresh_cookie(
        &cookies.refresh,
        session::REFRESH_TTL_SECONDS,
        secure,
    ));
}

pub(crate) fn add_mfa_cookie(
    response: &mut Response,
    service: &AccountService,
    challenge: &str,
    expires_at: u64,
    now: u64,
) {
    let max_age = expires_at.saturating_sub(now).max(1);
    response.headers.push(cookies::mfa_cookie(
        challenge,
        max_age,
        service.auth.secure_cookie(),
    ));
}

pub(crate) fn clear_session_cookies(response: &mut Response, service: &AccountService) {
    let secure = service.auth.secure_cookie();
    response.headers.push(cookies::clear_access_cookie(secure));
    response.headers.push(cookies::clear_refresh_cookie(secure));
}

pub(crate) fn clear_all_cookies(response: &mut Response, service: &AccountService) {
    clear_session_cookies(response, service);
    response
        .headers
        .push(cookies::clear_mfa_cookie(service.auth.secure_cookie()));
}

pub(crate) fn clear_mfa_cookie(response: &mut Response, service: &AccountService) {
    response
        .headers
        .push(cookies::clear_mfa_cookie(service.auth.secure_cookie()));
}

pub(crate) fn refresh_cookie_value(request: &Request) -> Option<String> {
    cookies::cookie_value(request, REFRESH_COOKIE)
}
