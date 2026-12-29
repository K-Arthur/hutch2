//! Account-management web form handlers: reauthentication, password change,
//! email change, MFA enrollment/recovery, session and device revocation, token
//! rotation and account deletion. Each form is CSRF- and Origin-checked and
//! re-renders the account page with a clear error state on refusal.

use crate::auth::model::SessionRecord;
use crate::auth::ops::SessionCookies as Cookies;
use crate::auth::ops_manage::ReauthInput;
use crate::auth::{ops_account, ops_manage, ops_mfa};
use crate::auth_routes::{clear_all_cookies, form_value, require_csrf};
use crate::auth_web_render::{PageExtras, render_account, web_error};
use crate::error::ApiError;
use crate::http::{Request, Response};
use crate::server::AccountService;

pub fn route(service: &AccountService, request: &Request) -> Option<Response> {
    let result = match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/web/reauth") => web_reauth(service, request),
        ("POST", "/web/password/change") => web_change_password(service, request),
        ("POST", "/web/email/change") => web_email_change(service, request),
        ("POST", "/web/mfa/enroll") => web_mfa_enroll(service, request),
        ("POST", "/web/mfa/confirm") => web_mfa_confirm(service, request),
        ("POST", "/web/mfa/disable") => web_mfa_disable(service, request),
        ("POST", "/web/mfa/recovery-codes") => web_mfa_recovery(service, request),
        ("POST", "/web/sessions/revoke") => web_revoke_session(service, request),
        ("POST", "/web/sessions/revoke-others") => web_revoke_others(service, request),
        ("POST", "/web/logout-all") => web_logout_all(service, request),
        ("POST", "/web/devices/remove") => web_remove_device(service, request),
        ("POST", "/web/account-token/rotate") => web_rotate_token(service, request),
        ("POST", "/web/account/delete") => web_delete_account(service, request),
        _ => return None,
    };
    Some(result.unwrap_or_else(web_error))
}

struct WebAction {
    session: SessionRecord,
    refreshed: Option<Cookies>,
}

fn begin(
    service: &AccountService,
    request: &Request,
) -> Result<Result<WebAction, Response>, ApiError> {
    let (session, refreshed) =
        match crate::auth_web::unpack(crate::auth_web::active(service, request)?) {
            Ok(parts) => parts,
            Err(response) => return Ok(Err(response)),
        };
    if let Err(error) = require_csrf(service, request, &session) {
        return Ok(Err(web_error(error)));
    }
    Ok(Ok(WebAction { session, refreshed }))
}

fn show(
    service: &AccountService,
    action: WebAction,
    extras: PageExtras,
) -> Result<Response, ApiError> {
    render_account(service, &action.session, action.refreshed, extras)
}

fn show_error(
    service: &AccountService,
    action: WebAction,
    error: &ApiError,
) -> Result<Response, ApiError> {
    show(
        service,
        action,
        PageExtras {
            error: Some(error.message.clone()),
            ..PageExtras::default()
        },
    )
}

fn form_input(request: &Request) -> ReauthInputOwned {
    ReauthInputOwned {
        password: form_value(request, "password").unwrap_or_default(),
        code: form_value(request, "code").unwrap_or_default(),
        recovery_code: form_value(request, "recovery_code").unwrap_or_default(),
    }
}

struct ReauthInputOwned {
    password: String,
    code: String,
    recovery_code: String,
}

fn web_reauth(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    let input = form_input(request);
    let reauth = ReauthInput {
        password: &input.password,
        code: &input.code,
        recovery_code: &input.recovery_code,
    };
    match ops_manage::reauth(service, request, &action.session, &reauth) {
        Ok(()) => Ok(Response::redirect(
            303,
            "/account?notice=reauth".to_string(),
        )),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_change_password(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    let input = form_input(request);
    let current = form_value(request, "current_password").unwrap_or_default();
    let new_password = form_value(request, "new_password").unwrap_or_default();
    let change = ops_manage::PasswordChangeInput {
        current_password: &current,
        new_password: &new_password,
        code: &input.code,
        recovery_code: &input.recovery_code,
    };
    match ops_manage::change_password(service, request, &action.session, &change) {
        Ok(()) => {
            let mut response = Response::redirect(303, "/signin?changed=1".to_string());
            clear_all_cookies(&mut response, service);
            Ok(response)
        }
        Err(error) => show_error(service, action, &error),
    }
}

fn web_email_change(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    let new_email = form_value(request, "new_email").unwrap_or_default();
    match ops_account::email_change_request(service, request, &action.session, &new_email) {
        Ok(()) => Ok(Response::redirect(
            303,
            "/account?notice=email_change_sent".to_string(),
        )),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_mfa_enroll(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    match ops_mfa::enroll(service, &action.session) {
        Ok(enrollment) => show(
            service,
            action,
            PageExtras {
                enrollment: Some((enrollment.secret, enrollment.uri)),
                ..PageExtras::default()
            },
        ),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_mfa_confirm(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    let code = form_value(request, "code").unwrap_or_default();
    match ops_mfa::confirm(service, &action.session, &code) {
        Ok(codes) => show(
            service,
            action,
            PageExtras {
                recovery_codes: Some(codes),
                ..PageExtras::default()
            },
        ),
        Err(error) => {
            let enrollment = ops_mfa::pending_enrollment(service, &action.session)
                .ok()
                .flatten()
                .map(|item| (item.secret, item.uri));
            show(
                service,
                action,
                PageExtras {
                    error: Some(error.message),
                    enrollment,
                    ..PageExtras::default()
                },
            )
        }
    }
}

fn web_mfa_disable(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    match ops_mfa::disable(service, &action.session) {
        Ok(()) => Ok(Response::redirect(
            303,
            "/account?notice=mfa_disabled".to_string(),
        )),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_mfa_recovery(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    match ops_mfa::regenerate_recovery_codes(service, &action.session) {
        Ok(codes) => show(
            service,
            action,
            PageExtras {
                recovery_codes: Some(codes),
                ..PageExtras::default()
            },
        ),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_revoke_session(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    let target = form_value(request, "session_id").unwrap_or_default();
    match ops_manage::revoke_session(service, &action.session, &target) {
        Ok(removed) if target == action.session.id => {
            if removed {
                let mut response = Response::redirect(303, "/signin?signed_out=1".to_string());
                clear_all_cookies(&mut response, service);
                Ok(response)
            } else {
                Ok(Response::redirect(303, "/account".to_string()))
            }
        }
        Ok(_) => Ok(Response::redirect(
            303,
            "/account?notice=session_revoked".to_string(),
        )),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_revoke_others(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    match ops_manage::revoke_other_sessions(service, &action.session) {
        Ok(_) => Ok(Response::redirect(
            303,
            "/account?notice=sessions_revoked".to_string(),
        )),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_logout_all(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    match ops_manage::logout_all(service, &action.session) {
        Ok(_) => {
            let mut response = Response::redirect(303, "/signin?signed_out=1".to_string());
            clear_all_cookies(&mut response, service);
            Ok(response)
        }
        Err(error) => show_error(service, action, &error),
    }
}

fn web_remove_device(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    let device_id = form_value(request, "device_id").unwrap_or_default();
    match ops_account::remove_device(service, &action.session, &device_id) {
        Ok(_) => Ok(Response::redirect(
            303,
            "/account?notice=device_removed".to_string(),
        )),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_rotate_token(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    match ops_manage::rotate_account_token(service, &action.session) {
        Ok(token) => show(
            service,
            action,
            PageExtras {
                account_token: Some(token),
                ..PageExtras::default()
            },
        ),
        Err(error) => show_error(service, action, &error),
    }
}

fn web_delete_account(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let action = match begin(service, request)? {
        Ok(action) => action,
        Err(response) => return Ok(response),
    };
    let input = form_input(request);
    let reauth = ReauthInput {
        password: &input.password,
        code: &input.code,
        recovery_code: &input.recovery_code,
    };
    let confirm = form_value(request, "confirm").unwrap_or_default();
    match ops_account::delete_account(service, request, &action.session, &reauth, &confirm) {
        Ok(()) => {
            let mut response = Response::redirect(303, "/signin?deleted=1".to_string());
            clear_all_cookies(&mut response, service);
            Ok(response)
        }
        Err(error) => show_error(service, action, &error),
    }
}
