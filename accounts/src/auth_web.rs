//! Session-cookie web pages and form handlers: sign-up, sign-in, MFA
//! challenge, password reset, email verification/change, account page and
//! plan/trial forms. No account bearer token is ever placed in a URL, hidden
//! field or HTML fragment.

use crate::auth::cookies::{MFA_COOKIE, cookie_value};
use crate::auth::ops;
use crate::auth::ops_manage;
use crate::auth::{ops_account, ops_mfa};
use crate::auth_pages;
use crate::auth_routes::{
    add_mfa_cookie, add_session_cookies, clear_all_cookies, clear_mfa_cookie,
    clear_session_cookies, form_value, require_csrf,
};
use crate::auth_web_render::{
    PageExtras, WebSessionState, render_account, request_notice, web_error, web_session,
};
use crate::error::ApiError;
use crate::handlers;
use crate::http::{Request, Response};
use crate::server::AccountService;

pub fn route(service: &AccountService, request: &Request) -> Option<Response> {
    let result = match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/signup") => Ok(page(200, auth_pages::signup_page(None, None))),
        ("POST", "/web/signup") => web_signup(service, request),
        ("GET", "/signin") => Ok(page(200, signin_page_for(request))),
        ("POST", "/web/signin") => web_signin(service, request),
        ("POST", "/web/signout") => web_signout(service, request),
        ("GET", "/mfa") => Ok(page(
            200,
            auth_pages::mfa_page(None, cookie_value(request, MFA_COOKIE).is_none()),
        )),
        ("POST", "/web/mfa") => web_mfa(service, request),
        ("GET", "/forgot") => Ok(page(200, auth_pages::forgot_page(None, None))),
        ("POST", "/web/forgot") => web_forgot(service, request),
        ("GET", "/reset") => reset_get(request),
        ("POST", "/web/reset") => web_reset(service, request),
        ("GET", "/verify") => web_verify(service, request),
        ("POST", "/web/verify/resend") => web_verify_resend(service, request),
        ("GET", "/verify-email") => web_verify_email_change(service, request),
        ("POST", "/web/checkout") => web_checkout(service, request),
        ("POST", "/web/trial") => web_trial(service, request),
        ("GET", "/account") => account_get(service, request),
        _ => {
            if let Some(response) = crate::auth_web_security::route(service, request) {
                return Some(response);
            }
            return None;
        }
    };
    Some(result.unwrap_or_else(web_error))
}

fn page(status: u16, body: String) -> Response {
    Response::html(status, body)
}

fn signin_page_for(request: &Request) -> String {
    let pairs = crate::html::form_pairs(&request.query, "");
    let mut message = None;
    for (key, _) in &pairs {
        let text = match key.as_str() {
            "signup" => {
                "If that address can be used, your account is ready. Check your email for a verification link if one is needed, then sign in."
            }
            "reset" => "Your password has been reset. Sign in with the new password.",
            "changed" => "Your password was changed. Sign in with the new password.",
            "verified" => "Your email is verified. Sign in to continue.",
            "email_changed" => "Your email address was changed. Sign in with the new address.",
            "signed_out" => "You are signed out.",
            "deleted" => "Your account was deleted and its data was erased.",
            "expired" => "Your session expired. Sign in again to continue.",
            _ => continue,
        };
        message = Some(text);
        break;
    }
    auth_pages::signin_page(message, None)
}

fn web_signup(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let email = form_value(request, "email").unwrap_or_default();
    let password = form_value(request, "password").unwrap_or_default();
    match crate::auth::ops_signup::signup(service, request, &email, &password) {
        Ok(_) => Ok(Response::redirect(303, "/signin?signup=1".to_string())),
        Err(error) => Ok(page(
            error.status,
            auth_pages::signup_page(Some(&error.message), None),
        )),
    }
}

fn web_signin(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let email = form_value(request, "email").unwrap_or_default();
    let password = form_value(request, "password").unwrap_or_default();
    match ops::signin(service, request, &email, &password, "web") {
        Ok(ops::SigninOutcome::Session(cookies)) => {
            let mut response = Response::redirect(303, "/account".to_string());
            add_session_cookies(&mut response, service, &cookies);
            clear_mfa_cookie(&mut response, service);
            Ok(response)
        }
        Ok(ops::SigninOutcome::MfaRequired {
            challenge,
            expires_at,
        }) => {
            let mut response = Response::redirect(303, "/mfa".to_string());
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
        Err(error) => Ok(page(
            error.status,
            auth_pages::signin_page(None, Some(&error.message)),
        )),
    }
}

fn web_mfa(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let Some(raw) = cookie_value(request, MFA_COOKIE) else {
        return Ok(page(401, auth_pages::mfa_page(None, true)));
    };
    let code = form_value(request, "code").unwrap_or_default();
    let recovery = form_value(request, "recovery_code").unwrap_or_default();
    match ops_mfa::verify_signin(service, &raw, &code, &recovery, "web") {
        Ok(cookies) => {
            let mut response = Response::redirect(303, "/account".to_string());
            add_session_cookies(&mut response, service, &cookies);
            clear_mfa_cookie(&mut response, service);
            Ok(response)
        }
        Err(error) => {
            let expired = error.code == "mfa_challenge_invalid";
            let mut response = page(
                error.status,
                auth_pages::mfa_page(Some(&error.message), expired),
            );
            if expired {
                clear_mfa_cookie(&mut response, service);
            }
            Ok(response)
        }
    }
}

fn web_signout(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let (session, _) = match unpack(active(service, request)?) {
        Ok(parts) => parts,
        Err(response) => return Ok(response),
    };
    if let Err(error) = require_csrf(service, request, &session) {
        return Ok(web_error(error));
    }
    ops::signout(service, &session.id, &session.account_id)?;
    let mut response = Response::redirect(303, "/signin?signed_out=1".to_string());
    clear_all_cookies(&mut response, service);
    Ok(response)
}

fn web_forgot(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let email = form_value(request, "email").unwrap_or_default();
    match ops_manage::reset_request(service, request, &email) {
        Ok(()) => Ok(page(
            202,
            auth_pages::forgot_page(
                Some("If an account exists for that email, a reset link has been sent."),
                None,
            ),
        )),
        Err(error) => Ok(page(
            error.status,
            auth_pages::forgot_page(None, Some(&error.message)),
        )),
    }
}

fn reset_get(request: &Request) -> Result<Response, ApiError> {
    let token = query_value(request, "token");
    if token.is_empty() {
        return Ok(page(
            400,
            auth_pages::message_page("Reset link invalid", "The reset link is missing its token."),
        ));
    }
    Ok(page(200, auth_pages::reset_page(&token, None)))
}

fn web_reset(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let token = form_value(request, "token").unwrap_or_default();
    let password = form_value(request, "password").unwrap_or_default();
    match ops_manage::reset_confirm(service, &token, &password) {
        Ok(()) => {
            let mut response = Response::redirect(303, "/signin?reset=1".to_string());
            clear_all_cookies(&mut response, service);
            Ok(response)
        }
        Err(error) => Ok(page(
            error.status,
            auth_pages::reset_page(&token, Some(&error.message)),
        )),
    }
}

fn web_verify(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let token = query_value(request, "token");
    match ops_manage::verify_email(service, &token) {
        Ok(()) => Ok(page(
            200,
            auth_pages::message_page(
                "Email verified",
                "Your email address is verified. You can sign in.",
            ),
        )),
        Err(error) => Ok(page(
            error.status,
            auth_pages::message_page("Verification failed", &error.message),
        )),
    }
}

fn web_verify_resend(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let email = form_value(request, "email").unwrap_or_default();
    match ops_manage::request_verification(service, request, &email) {
        Ok(()) => Ok(page(
            200,
            auth_pages::signin_page(
                Some("If that address needs verification, a new link has been sent."),
                None,
            ),
        )),
        Err(error) => Ok(page(
            error.status,
            auth_pages::signin_page(None, Some(&error.message)),
        )),
    }
}

fn web_verify_email_change(
    service: &AccountService,
    request: &Request,
) -> Result<Response, ApiError> {
    let token = query_value(request, "token");
    match ops_account::confirm_email_change(service, &token) {
        Ok(done) => {
            if service.auth.mail_configured() {
                ops_account::send_email_changed_notice(service, &done.old_email, &done.new_email);
            }
            let mut response = Response::redirect(303, "/signin?email_changed=1".to_string());
            clear_all_cookies(&mut response, service);
            Ok(response)
        }
        Err(error) => Ok(page(
            error.status,
            auth_pages::message_page("Email change failed", &error.message),
        )),
    }
}

fn web_checkout(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let (session, _) = match unpack(active(service, request)?) {
        Ok(parts) => parts,
        Err(response) => return Ok(response),
    };
    if let Err(error) = require_csrf(service, request, &session) {
        return Ok(web_error(error));
    }
    let account = ops_account::load_account_public(service, &session.account_id)?;
    let plan = form_value(request, "plan").unwrap_or_default();
    let supporter =
        form_value(request, "supporter_amount_cents").and_then(|text| text.parse::<u64>().ok());
    match handlers::start_checkout_for(
        service,
        request,
        &account.id,
        &account.email,
        &plan,
        supporter,
    ) {
        Ok(session_url) => Ok(Response::redirect(303, session_url.url)),
        Err(error) => Ok(page(
            error.status,
            auth_pages::message_page("Checkout unavailable", &error.message),
        )),
    }
}

fn web_trial(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let (session, _) = match unpack(active(service, request)?) {
        Ok(parts) => parts,
        Err(response) => return Ok(response),
    };
    if let Err(error) = require_csrf(service, request, &session) {
        return Ok(web_error(error));
    }
    match handlers::start_trial_for(service, &session.account_id) {
        Ok(_) => Ok(Response::redirect(303, "/account".to_string())),
        Err(error) => Ok(page(
            error.status,
            auth_pages::message_page("Trial unavailable", &error.message),
        )),
    }
}

fn account_get(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let (session, refreshed) = match unpack(active(service, request)?) {
        Ok(parts) => parts,
        Err(response) => return Ok(response),
    };
    let extras = PageExtras {
        notice: request_notice(request),
        ..PageExtras::default()
    };
    render_account(service, &session, refreshed, extras)
}

pub(crate) struct ActiveSession {
    pub session: crate::auth::model::SessionRecord,
    pub refreshed: Option<ops::SessionCookies>,
}

pub(crate) enum Active {
    Session(Box<ActiveSession>),
    Redirect(Response),
}

pub(crate) fn active(service: &AccountService, request: &Request) -> Result<Active, ApiError> {
    match web_session(service, request)? {
        WebSessionState::Active(active) => {
            let active = *active;
            Ok(Active::Session(Box::new(ActiveSession {
                session: active.session,
                refreshed: active.refreshed,
            })))
        }
        WebSessionState::Redirect(response) => Ok(Active::Redirect(*response)),
    }
}

pub(crate) fn unpack(
    active: Active,
) -> Result<
    (
        crate::auth::model::SessionRecord,
        Option<ops::SessionCookies>,
    ),
    Response,
> {
    match active {
        Active::Session(boxed) => {
            let active = *boxed;
            Ok((active.session, active.refreshed))
        }
        Active::Redirect(response) => Err(response),
    }
}

pub(crate) fn query_value(request: &Request, name: &str) -> String {
    crate::html::form_pairs(&request.query, "")
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
        .unwrap_or_default()
}
