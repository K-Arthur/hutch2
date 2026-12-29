//! JSON `/v1/auth/*` routes and shared session/CSRF helpers for the web
//! pages. Cookie-authenticated mutations require a per-session CSRF token and
//! a matching Origin/Referer when the browser sends one.

use serde_json::{Value, json};

use crate::auth::cookies::{self, ACCESS_COOKIE, CSRF_FIELD, CSRF_HEADER, REFRESH_COOKIE};
use crate::auth::model::SessionRecord;
use crate::auth::ops::{self, SessionCookies};
use crate::auth::{ops_manage, session};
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
    let method = request.method.as_str();
    let response = match (method, rest) {
        ("POST", ["signup"]) => signup(service, request),
        ("POST", ["signin"]) => signin(service, request),
        ("POST", ["refresh"]) => refresh(service, request),
        ("POST", ["signout"]) => signout(service, request),
        ("POST", ["logout-all"]) => logout_all(service, request),
        ("POST", ["reauth"]) => reauth(service, request),
        ("GET", ["sessions"]) => list_sessions(service, request),
        ("DELETE", ["sessions", id]) => revoke_session(service, request, id),
        ("POST", ["password", "change"]) => change_password(service, request),
        ("POST", ["password", "reset", "request"]) => reset_request(service, request),
        ("POST", ["password", "reset", "confirm"]) => reset_confirm(service, request),
        ("POST", ["email", "verify", "request"]) => verify_request(service, request),
        ("POST", ["email", "verify"]) => verify_confirm(service, request),
        ("POST", ["account-token", "rotate"]) => rotate_token(service, request),
        ("GET", ["audit"]) => account_audit(service, request),
        _ => return Response::text(404, "not found\n"),
    };
    response.unwrap_or_else(error_response)
}

fn signup(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let email = body_str(&body, "email")?;
    let password = body_str(&body, "password")?;
    let result = ops::signup(service, request, email, password, "api")?;
    let payload = json!({
        "account_id": result.account_id,
        "email": result.email,
        "verification_sent": result.verification_sent,
        "verification_required": result.cookies.is_none(),
    });
    let mut response = Response::json(201, payload.to_string());
    if let Some(cookies) = &result.cookies {
        add_session_cookies(&mut response, service, cookies);
    }
    Ok(response)
}

fn signin(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let email = body_str(&body, "email")?;
    let password = body_str(&body, "password")?;
    let label = body.get("label").and_then(Value::as_str).unwrap_or("api");
    let cookies = ops::signin(service, email, password, label)?;
    Ok(session_response(service, cookies, 200))
}

fn refresh(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let raw = cookies::cookie_value(request, REFRESH_COOKIE)
        .ok_or_else(|| ApiError::unauthorized("a refresh cookie is required"))?;
    if let Some(current) = session::find_by_refresh(&service.store, &raw, service.now())? {
        require_csrf(service, request, &current)?;
    }
    let cookies = ops::refresh(service, &raw)?;
    Ok(session_response(service, cookies, 200))
}

fn signout(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    ops::signout(service, &session.id, &session.account_id)?;
    let mut response = Response::json(200, json!({"signed_out": true}).to_string());
    clear_session_cookies(&mut response, service);
    Ok(response)
}

fn logout_all(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let revoked = ops_manage::logout_all(service, &session)?;
    let mut response = Response::json(200, json!({"revoked": revoked}).to_string());
    clear_session_cookies(&mut response, service);
    Ok(response)
}

fn reauth(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let body = json_body(request)?;
    let password = body_str(&body, "password")?;
    ops_manage::reauth(service, &session, password)?;
    Ok(Response::json(
        200,
        json!({"reauthenticated": true}).to_string(),
    ))
}

fn list_sessions(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    let sessions = ops_manage::list_sessions(service, &session)?;
    Ok(Response::json(
        200,
        json!({"sessions": sessions}).to_string(),
    ))
}

fn revoke_session(
    service: &AccountService,
    request: &Request,
    target_id: &str,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let removed = ops_manage::revoke_session(service, &session, target_id)?;
    let mut response = Response::json(200, json!({"revoked": removed}).to_string());
    if target_id == session.id {
        clear_session_cookies(&mut response, service);
    }
    Ok(response)
}

fn change_password(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let body = json_body(request)?;
    let current = body_str(&body, "current_password")?;
    let new_password = body_str(&body, "new_password")?;
    ops_manage::change_password(service, &session, current, new_password)?;
    let mut response = Response::json(200, json!({"changed": true}).to_string());
    clear_session_cookies(&mut response, service);
    Ok(response)
}

fn reset_request(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let email = body_str(&body, "email")?;
    service.auth.check_origin(request)?;
    ops_manage::reset_request(service, request, email)?;
    Ok(Response::json(
        202,
        json!({
            "status": "accepted",
            "message": "If an account exists for that email, a reset link has been sent."
        })
        .to_string(),
    ))
}

fn reset_confirm(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let token = body_str(&body, "token")?;
    let password = body_str(&body, "password")?;
    ops_manage::reset_confirm(service, token, password)?;
    Ok(Response::json(200, json!({"reset": true}).to_string()))
}

fn verify_request(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    ops_manage::send_verification(service, request, &session)?;
    Ok(Response::json(200, json!({"sent": true}).to_string()))
}

fn verify_confirm(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let token = body_str(&body, "token")?;
    ops_manage::verify_email(service, token)?;
    Ok(Response::json(200, json!({"verified": true}).to_string()))
}

fn rotate_token(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let token = ops_manage::rotate_account_token(service, &session)?;
    Ok(Response::json(
        200,
        json!({"account_token": token}).to_string(),
    ))
}

fn account_audit(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    let events = ops_manage::account_audit(service, &session)?;
    Ok(Response::json(200, json!({"events": events}).to_string()))
}

pub(crate) fn json_body(request: &Request) -> Result<Value, ApiError> {
    serde_json::from_slice(&request.body)
        .map_err(|_| ApiError::bad_request("the body must be JSON"))
}

pub(crate) fn body_str<'a>(body: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    body.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request(format!("{name} is required")))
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

fn csrf_error() -> ApiError {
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

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn session_response(service: &AccountService, cookies: SessionCookies, status: u16) -> Response {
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
    let access = cookies::access_cookie(&cookies.access, session::ACCESS_TTL_SECONDS, secure);
    let refresh = cookies::refresh_cookie(&cookies.refresh, session::REFRESH_TTL_SECONDS, secure);
    response.headers.push(access);
    response.headers.push(refresh);
}

pub(crate) fn clear_session_cookies(response: &mut Response, service: &AccountService) {
    let secure = service.auth.secure_cookie();
    response.headers.push(cookies::clear_access_cookie(secure));
    response.headers.push(cookies::clear_refresh_cookie(secure));
}
