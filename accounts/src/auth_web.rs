//! Session-cookie web pages and form handlers: sign-up, sign-in, password
//! reset, email verification, account page and plan/trial forms. No account
//! bearer token is ever placed in a URL, hidden field or HTML fragment.

use crate::auth::ops;
use crate::auth::ops_manage;
use crate::auth_pages;
use crate::auth_routes::{
    add_session_cookies, clear_session_cookies, error_response, form_value, require_csrf,
    require_session,
};
use crate::entitlement;
use crate::error::ApiError;
use crate::handlers;
use crate::http::{Request, Response};
use crate::plans;
use crate::server::AccountService;
use crate::store::Account;

pub fn route(service: &AccountService, request: &Request) -> Option<Response> {
    let path = request.path.as_str();
    let method = request.method.as_str();
    let response = match (method, path) {
        ("GET", "/signup") => Ok(page(200, auth_pages::signup_page(None, None))),
        ("POST", "/web/signup") => web_signup(service, request),
        ("GET", "/signin") => Ok(signin_get(request)),
        ("POST", "/web/signin") => web_signin(service, request),
        ("POST", "/web/signout") => web_signout(service, request),
        ("GET", "/forgot") => Ok(page(200, auth_pages::forgot_page(None, None))),
        ("POST", "/web/forgot") => web_forgot(service, request),
        ("GET", "/reset") => reset_get(request),
        ("POST", "/web/reset") => web_reset(service, request),
        ("GET", "/verify") => web_verify(service, request),
        ("GET", "/account") => account_get(service, request),
        ("POST", "/web/checkout") => web_checkout(service, request),
        ("POST", "/web/trial") => web_trial(service, request),
        _ => return None,
    };
    Some(response.unwrap_or_else(error_response))
}

fn page(status: u16, body: String) -> Response {
    Response::html(status, body)
}

fn page_with_referrer(status: u16, body: String) -> Response {
    let mut response = Response::html(status, body);
    response
        .headers
        .push(("Referrer-Policy".to_string(), "no-referrer".to_string()));
    response
}

fn signin_get(request: &Request) -> Response {
    let pairs = crate::html::form_pairs(&request.query, "");
    let message = pairs.iter().find_map(|(key, value)| match key.as_str() {
        "reset" => Some("Your password has been reset. Sign in with the new password.".to_string()),
        "expired" => Some("Your session expired. Sign in again to continue.".to_string()),
        "verified" => Some("Your email is verified. Sign in to continue.".to_string()),
        _ => {
            let _ = value;
            None
        }
    });
    page(200, auth_pages::signin_page(message.as_deref(), None))
}

fn web_signup(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let email = form_value(request, "email").unwrap_or_default();
    let password = form_value(request, "password").unwrap_or_default();
    match ops::signup(service, request, &email, &password, "web") {
        Ok(result) => match result.cookies {
            Some(cookies) => {
                let mut response = Response::redirect(303, "/account".to_string());
                add_session_cookies(&mut response, service, &cookies);
                Ok(response)
            }
            None => Ok(page(
                200,
                auth_pages::signup_page(
                    None,
                    Some("Check your email for the verification link, then sign in."),
                ),
            )),
        },
        Err(error) => {
            let message = match error.code {
                "email_taken" => {
                    "That email cannot be used for a new account. Try signing in instead."
                }
                _ => error.message.as_str(),
            };
            Ok(page(
                error.status,
                auth_pages::signup_page(Some(message), None),
            ))
        }
    }
}

fn web_signin(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let email = form_value(request, "email").unwrap_or_default();
    let password = form_value(request, "password").unwrap_or_default();
    match ops::signin(service, &email, &password, "web") {
        Ok(cookies) => {
            let mut response = Response::redirect(303, "/account".to_string());
            add_session_cookies(&mut response, service, &cookies);
            Ok(response)
        }
        Err(error) => Ok(page(
            error.status,
            auth_pages::signin_page(None, Some(&error.message)),
        )),
    }
}

fn web_signout(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = match require_session(service, request) {
        Ok(session) => session,
        Err(_) => return Ok(Response::redirect(303, "/signin".to_string())),
    };
    require_csrf(service, request, &session)?;
    ops::signout(service, &session.id, &session.account_id)?;
    let mut response = Response::redirect(303, "/".to_string());
    clear_session_cookies(&mut response, service);
    Ok(response)
}

fn web_forgot(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let email = form_value(request, "email").unwrap_or_default();
    match ops_manage::reset_request(service, request, &email) {
        Ok(()) => Ok(page(
            200,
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
    let pairs = crate::html::form_pairs(&request.query, "");
    let token = pairs
        .iter()
        .find(|(key, _)| key == "token")
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    if token.is_empty() {
        return Ok(page_with_referrer(
            400,
            auth_pages::message_page("Reset link invalid", "The reset link is missing its token."),
        ));
    }
    Ok(page_with_referrer(
        200,
        auth_pages::reset_page(&token, None),
    ))
}

fn web_reset(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    service.auth.check_origin(request)?;
    let token = form_value(request, "token").unwrap_or_default();
    let password = form_value(request, "password").unwrap_or_default();
    match ops_manage::reset_confirm(service, &token, &password) {
        Ok(()) => Ok(Response::redirect(303, "/signin?reset=1".to_string())),
        Err(error) => Ok(page_with_referrer(
            error.status,
            auth_pages::reset_page(&token, Some(&error.message)),
        )),
    }
}

fn web_verify(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let pairs = crate::html::form_pairs(&request.query, "");
    let token = pairs
        .iter()
        .find(|(key, _)| key == "token")
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    match ops_manage::verify_email(service, &token) {
        Ok(()) => Ok(page_with_referrer(
            200,
            auth_pages::message_page(
                "Email verified",
                "Your email address is verified. You can sign in.",
            ),
        )),
        Err(error) => Ok(page_with_referrer(
            error.status,
            auth_pages::message_page("Verification failed", &error.message),
        )),
    }
}

fn account_get(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = match require_session(service, request) {
        Ok(session) => session,
        Err(error) if error.code == "session_expired" => {
            return Ok(Response::redirect(303, "/signin?expired=1".to_string()));
        }
        Err(_) => return Ok(Response::redirect(303, "/signin".to_string())),
    };
    let account = load_account(service, &session.account_id)?;
    let entitlement = entitlement::compute(&account, service.now());
    let entitlement_json = serde_json::to_string(&entitlement).unwrap_or_else(|_| "{}".to_string());
    let forms = plan_forms(&session.csrf_token);
    Ok(page(
        200,
        auth_pages::account_page(
            &account.email,
            &entitlement_json,
            &session.csrf_token,
            account.email_verified,
            &forms,
        ),
    ))
}

fn plan_forms(csrf_token: &str) -> String {
    let csrf = auth_pages::escape(csrf_token);
    let plans_html = plans::plans()
        .into_iter()
        .map(|plan| {
            format!(
                r#"<form method="POST" action="/web/checkout">
  <input type="hidden" name="csrf_token" value="{csrf}">
  <input type="hidden" name="plan" value="{id}">
  <button type="submit">{name} — {price}</button>
</form>"#,
                csrf = csrf,
                id = plan.id,
                name = auth_pages::escape(plan.name),
                price = auth_pages::escape(plan.price_label),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"{plans_html}
<form method="POST" action="/web/trial">
  <input type="hidden" name="csrf_token" value="{csrf}">
  <button type="submit">Start the 30-day trial, no card</button>
</form>"#
    )
}

fn web_checkout(service: &AccountService, request: &Request) -> Result<Response, ApiError> {
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    let account = load_account(service, &session.account_id)?;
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
    let session = require_session(service, request)?;
    require_csrf(service, request, &session)?;
    match handlers::start_trial_for(service, &session.account_id) {
        Ok(_) => Ok(Response::redirect(303, "/account".to_string())),
        Err(error) => Ok(page(
            error.status,
            auth_pages::message_page("Trial unavailable", &error.message),
        )),
    }
}

fn load_account(service: &AccountService, account_id: &str) -> Result<Account, ApiError> {
    service.store.read(|data| {
        data.accounts
            .iter()
            .find(|account| account.id == account_id)
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("the account no longer exists"))
    })?
}
