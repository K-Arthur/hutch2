//! JSON routes for security-sensitive account operations: MFA enrollment and
//! recovery, email change, household device removal, account deletion, legacy
//! bearer token rotation and the account-scoped audit trail.

use serde_json::json;

use crate::auth::ops_account;
use crate::auth::ops_manage::{self, ReauthInput};
use crate::auth::ops_mfa;
use crate::error::ApiError;
use crate::http::{Request, Response};
use crate::server::AccountService;

use crate::auth_routes::{
    body_str, clear_all_cookies, json_body, json_body_or_empty, optional_str, require_csrf,
    require_session,
};

pub(crate) fn mfa_status(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    Ok(Response::json(
        200,
        ops_mfa::status(service, &session)?.to_string(),
    ))
}

pub(crate) fn mfa_enroll(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let enrollment = ops_mfa::enroll(service, &session)?;
    Ok(Response::json(
        200,
        json!({
            "secret": enrollment.secret,
            "otpauth_uri": enrollment.uri,
        })
        .to_string(),
    ))
}

pub(crate) fn mfa_confirm(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let body = json_body(request)?;
    let code = body_str(&body, "code")?;
    let codes = ops_mfa::confirm(service, &session, code)?;
    Ok(Response::json(
        200,
        json!({"enabled": true, "recovery_codes": codes}).to_string(),
    ))
}

pub(crate) fn mfa_disable(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let _ = json_body_or_empty(request)?;
    ops_mfa::disable(service, &session)?;
    Ok(Response::json(200, json!({"enabled": false}).to_string()))
}

pub(crate) fn mfa_regenerate(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let codes = ops_mfa::regenerate_recovery_codes(service, &session)?;
    Ok(Response::json(
        200,
        json!({"recovery_codes": codes}).to_string(),
    ))
}

pub(crate) fn email_change(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let body = json_body(request)?;
    let new_email = body_str(&body, "new_email")?;
    ops_account::email_change_request(service, request, &session, new_email)?;
    Ok(Response::json(
        202,
        json!({
            "status": "accepted",
            "message": "Check the new address for a confirmation link. The old address stays active until you confirm."
        })
        .to_string(),
    ))
}

pub(crate) fn email_change_confirm(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let body = json_body(request)?;
    let token = body_str(&body, "token")?;
    let done = ops_account::confirm_email_change(service, token)?;
    if service.auth.mail_configured() {
        ops_account::send_email_changed_notice(service, &done.old_email, &done.new_email);
    }
    let mut response = Response::json(
        200,
        json!({"changed": true, "email": done.new_email}).to_string(),
    );
    clear_all_cookies(&mut response, service);
    Ok(response)
}

pub(crate) fn account_delete(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let body = json_body(request)?;
    let input = ReauthInput {
        password: body_str(&body, "password")?,
        code: optional_str(&body, "code"),
        recovery_code: optional_str(&body, "recovery_code"),
    };
    let confirm = body_str(&body, "confirm")?;
    ops_account::delete_account(service, request, &session, &input, confirm)?;
    let mut response = Response::json(200, json!({"deleted": true}).to_string());
    clear_all_cookies(&mut response, service);
    Ok(response)
}

pub(crate) fn devices(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    let devices = ops_account::list_devices(service, &session)?;
    Ok(Response::json(200, json!({"devices": devices}).to_string()))
}

pub(crate) fn device_delete(
    service: &AccountService,
    request: &Request,
    device_id: &str,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let removed = ops_account::remove_device(service, &session, device_id)?;
    Ok(Response::json(200, json!({"removed": removed}).to_string()))
}

pub(crate) fn rotate_token(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let token = ops_manage::rotate_account_token(service, &session)?;
    Ok(Response::json(
        200,
        json!({"account_token": token}).to_string(),
    ))
}

pub(crate) fn audit(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    let events = ops_manage::account_audit(service, &session)?;
    Ok(Response::json(200, json!({"events": events}).to_string()))
}
