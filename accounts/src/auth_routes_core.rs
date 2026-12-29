//! Core JSON authentication routes: sign-up, sign-in, MFA challenge
//! verification, refresh, sign-out, session management, reauthentication,
//! password change and recovery, and email verification.

use serde_json::json;

use crate::auth::cookies::{MFA_COOKIE, cookie_value};
use crate::auth::ops;
use crate::auth::ops_manage::{self, ReauthInput};
use crate::auth::session;
use crate::error::ApiError;
use crate::http::{Request, Response};
use crate::server::AccountService;

use crate::auth_routes::{
    add_mfa_cookie, body_str, clear_all_cookies, clear_mfa_cookie, clear_session_cookies,
    error_response, json_body, optional_str, refresh_cookie_value, request_label, require_csrf,
    require_session, session_response,
};

pub(crate) fn signup(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let body = json_body(request)?;
    let email = body_str(&body, "email")?;
    let password = body_str(&body, "password")?;
    let outcome = crate::auth::ops_signup::signup(service, request, email, password)?;
    let mut payload = ops::generic_accepted();
    payload["verification_sent"] = json!(outcome.verification_sent);
    Ok(Response::json(202, payload.to_string()))
}

pub(crate) fn signin(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let body = json_body(request)?;
    let email = body_str(&body, "email")?;
    let password = body_str(&body, "password")?;
    let label = request_label(request, body.get("label").and_then(|value| value.as_str()));
    match ops::signin(service, request, email, password, &label)? {
        ops::SigninOutcome::Session(cookies) => {
            let mut response = session_response(service, *cookies, 200);
            clear_mfa_cookie(&mut response, service);
            Ok(response)
        }
        ops::SigninOutcome::MfaRequired {
            challenge,
            expires_at,
        } => {
            let payload = json!({
                "mfa_required": true,
                "expires_at": expires_at,
            });
            let mut response = Response::json(202, payload.to_string());
            add_mfa_cookie(
                &mut response,
                service,
                &challenge,
                expires_at,
                service.now(),
            );
            clear_session_cookies(&mut response, service);
            Ok(response)
        }
    }
}

pub(crate) fn mfa_verify(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let Some(raw) = cookie_value(request, MFA_COOKIE) else {
        return Ok(mfa_challenge_error());
    };
    let body = json_body(request)?;
    let code = optional_str(&body, "code");
    let recovery = optional_str(&body, "recovery_code");
    let label = body
        .get("label")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    match crate::auth::ops_mfa::verify_signin(service, &raw, code, recovery, label) {
        Ok(cookies) => {
            let mut response = session_response(service, cookies, 200);
            clear_mfa_cookie(&mut response, service);
            Ok(response)
        }
        Err(error) => {
            let mut response = error_response(error.clone());
            if error.code == "mfa_challenge_invalid" {
                clear_mfa_cookie(&mut response, service);
            }
            Ok(response)
        }
    }
}

pub(crate) fn refresh(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let Some(raw) = refresh_cookie_value(request) else {
        return Ok(expired(service, "a refresh cookie is required"));
    };
    let Some(current) = session::find_for_refresh_csrf(&service.store, &raw)? else {
        return Ok(expired(service, "the session is invalid or has expired"));
    };
    require_csrf(service, request, &current)?;
    match ops::refresh(service, &raw)? {
        ops::RefreshOutcome::Refreshed(cookies) => Ok(session_response(service, *cookies, 200)),
        ops::RefreshOutcome::Stale => Ok(Response::json(
            401,
            json!({
                "error": {
                    "code": "refresh_in_progress",
                    "message": "another refresh is finishing; retry shortly"
                }
            })
            .to_string(),
        )),
        ops::RefreshOutcome::Invalid => {
            Ok(expired(service, "the session is invalid or has expired"))
        }
    }
}

pub(crate) fn signout(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    ops::signout(service, &session.id, &session.account_id)?;
    let mut response = Response::json(200, json!({"signed_out": true}).to_string());
    clear_all_cookies(&mut response, service);
    Ok(response)
}

pub(crate) fn logout_all(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let revoked = ops_manage::logout_all(service, &session)?;
    let mut response = Response::json(200, json!({"revoked": revoked}).to_string());
    clear_all_cookies(&mut response, service);
    Ok(response)
}

pub(crate) fn revoke_others(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let revoked = ops_manage::revoke_other_sessions(service, &session)?;
    Ok(Response::json(200, json!({"revoked": revoked}).to_string()))
}

pub(crate) fn reauth(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let body = json_body(request)?;
    let input = ReauthInput {
        password: body_str(&body, "password")?,
        code: optional_str(&body, "code"),
        recovery_code: optional_str(&body, "recovery_code"),
    };
    ops_manage::reauth(service, request, &session, &input)?;
    Ok(Response::json(
        200,
        json!({"reauthenticated": true}).to_string(),
    ))
}

pub(crate) fn list_sessions(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    let sessions = ops_manage::list_sessions(service, &session)?;
    Ok(Response::json(
        200,
        json!({"sessions": sessions}).to_string(),
    ))
}

pub(crate) fn revoke_session(
    service: &AccountService,
    request: &Request,
    target_id: &str,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let removed = ops_manage::revoke_session(service, &session, target_id)?;
    let mut response = Response::json(200, json!({"revoked": removed}).to_string());
    if target_id == session.id {
        clear_all_cookies(&mut response, service);
    }
    Ok(response)
}

pub(crate) fn change_password(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let body = json_body(request)?;
    let input = ops_manage::PasswordChangeInput {
        current_password: body_str(&body, "current_password")?,
        new_password: body_str(&body, "new_password")?,
        code: optional_str(&body, "code"),
        recovery_code: optional_str(&body, "recovery_code"),
    };
    ops_manage::change_password(service, request, &session, &input)?;
    let mut response = Response::json(200, json!({"changed": true}).to_string());
    clear_all_cookies(&mut response, service);
    Ok(response)
}

pub(crate) fn reset_request(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let body = json_body(request)?;
    let email = body_str(&body, "email")?;
    ops_manage::reset_request(service, request, email)?;
    Ok(Response::json(202, ops::generic_accepted().to_string()))
}

pub(crate) fn reset_confirm(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let token = body_str(&body, "token")?;
    let password = body_str(&body, "password")?;
    ops_manage::reset_confirm(service, token, password)?;
    let mut response = Response::json(200, json!({"reset": true}).to_string());
    clear_all_cookies(&mut response, service);
    Ok(response)
}

pub(crate) fn verify_request(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let body = json_body(request)?;
    let email = body_str(&body, "email")?;
    ops_manage::request_verification(service, request, email)?;
    Ok(Response::json(202, ops::generic_accepted().to_string()))
}

pub(crate) fn verify_confirm(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let token = body_str(&body, "token")?;
    ops_manage::verify_email(service, token)?;
    Ok(Response::json(200, json!({"verified": true}).to_string()))
}

fn expired(service: &AccountService, message: &str) -> Response {
    let mut response = Response::json(
        401,
        ApiError::new(401, "session_expired", message).to_json(),
    );
    clear_all_cookies(&mut response, service);
    response
}

fn mfa_challenge_error() -> Response {
    error_response(ApiError::new(
        401,
        "mfa_challenge_invalid",
        "the sign-in challenge is invalid or has expired; sign in again",
    ))
}
