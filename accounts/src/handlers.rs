//! HTTP route dispatch for accounts, checkout, webhooks, devices and sync.

use crate::entitlement;
use crate::html;
use crate::http::{Request, Response};
use crate::plans;
use crate::server::AccountService;
use crate::store::{self, ApiError, authenticate_by_id};
use crate::webhooks;

pub fn route(service: &AccountService, request: &Request) -> Response {
    let response = route_inner(service, request);
    harden(response, service)
}

fn route_inner(service: &AccountService, request: &Request) -> Response {
    if request.method == "OPTIONS" {
        return Response::text(405, "method not allowed\n");
    }
    if let Some(response) = crate::auth_web::route(service, request) {
        return response;
    }
    if let Some(response) = crate::auth_routes::route(service, request) {
        return response;
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/healthz") => Response::text(200, "ok\n"),
        ("GET", "/") | ("GET", "/checkout") => Response::html(200, html::checkout_page()),
        ("GET", "/plans") => Response::json(200, plans_json()),
        ("POST", "/v1/accounts") => create_account(service, request),
        ("POST", "/v1/stripe/webhook") => stripe_webhook(service, request),
        _ => {
            if let Some(response) = crate::handlers_accounts::route(service, request) {
                return response;
            }
            Response::text(404, "not found\n")
        }
    }
}

/// Apply browser hardening headers to every response. No CORS permission is
/// ever granted; pages carry a strict CSP and never load third-party resources.
fn harden(mut response: Response, service: &AccountService) -> Response {
    let headers = [
        ("X-Content-Type-Options", "nosniff".to_string()),
        ("Referrer-Policy", "no-referrer".to_string()),
        ("X-Frame-Options", "DENY".to_string()),
        ("Cross-Origin-Opener-Policy", "same-origin".to_string()),
        ("Cross-Origin-Resource-Policy", "same-origin".to_string()),
        (
            "Permissions-Policy",
            "camera=(), microphone=(), geolocation=()".to_string(),
        ),
        (
            "Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"
                .to_string(),
        ),
    ];
    for (name, value) in headers {
        if !response
            .headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            response.headers.push((name.to_string(), value));
        }
    }
    if service.auth.secure_cookie() {
        response.headers.push((
            "Strict-Transport-Security".to_string(),
            "max-age=31536000; includeSubDomains".to_string(),
        ));
    }
    response
}

fn plans_json() -> String {
    serde_json::json!({
        "plans": plans::plans(),
        "trial_days": plans::TRIAL_DAYS,
        "household": {"desktops": plans::MAX_DESKTOPS, "phones": plans::MAX_PHONES},
        "lapse_sentence": plans::LAPSE_SENTENCE,
        "free_lan_sentence": plans::FREE_LAN_SENTENCE,
        "founder_cap": plans::FOUNDER_CAP,
        "founder_guarantee_years": plans::FOUNDER_GUARANTEE_YEARS,
        "referral_max_months_per_year": plans::REFERRAL_MAX_MONTHS_PER_YEAR,
        "supporter_cents": {"min": plans::SUPPORTER_MIN_CENTS, "max": plans::SUPPORTER_MAX_CENTS},
    })
    .to_string()
}

fn error_response(error: ApiError) -> Response {
    Response::json(error.status, error.to_json())
}

fn create_account(service: &AccountService, request: &Request) -> Response {
    let body: serde_json::Value = match serde_json::from_slice(&request.body) {
        Ok(value) => value,
        Err(_) => return error_response(ApiError::bad_request("the body must be JSON")),
    };
    let email = body.get("email").and_then(|v| v.as_str()).unwrap_or("");
    match create_account_record(service, email) {
        Ok((account_id, token, referral_code)) => Response::json(
            201,
            serde_json::json!({
                "account_id": account_id,
                "token": token,
                "email": email.trim(),
                "referral_code": referral_code,
            })
            .to_string(),
        ),
        Err(error) => error_response(error),
    }
}

pub fn create_account_record(
    service: &AccountService,
    email: &str,
) -> Result<(String, String, String), ApiError> {
    let now = service.now();
    let (account, token) = store::new_account(email, now)?;
    let id = account.id.clone();
    let referral = account.referral_code.clone();
    let normalized = crate::auth::throttle::normalize_email(email);
    service.store.with(move |data| {
        if data
            .accounts
            .iter()
            .any(|existing| crate::auth::throttle::normalize_email(&existing.email) == normalized)
        {
            return Err(ApiError::conflict(
                "email_taken",
                "an account with this email already exists",
            ));
        }
        data.accounts.push(account);
        Ok(())
    })?;
    Ok((id, token, referral))
}

pub struct SessionUrl {
    pub id: String,
    pub url: String,
}

pub fn start_checkout(
    service: &AccountService,
    request: &Request,
    account_id: &str,
    token: &str,
    plan_id: &str,
    supporter_cents: Option<u64>,
) -> Result<SessionUrl, ApiError> {
    let (account_id, email) = service.store.read(|data| {
        let account = authenticate_by_id(data, account_id, token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        Ok((account.id.clone(), account.email.clone()))
    })??;
    start_checkout_for(
        service,
        request,
        &account_id,
        &email,
        plan_id,
        supporter_cents,
    )
}

/// Start a Stripe checkout session for an already authenticated account
/// (used by both the bearer API and the session-cookie web page).
pub fn start_checkout_for(
    service: &AccountService,
    request: &Request,
    account_id: &str,
    email: &str,
    plan_id: &str,
    supporter_cents: Option<u64>,
) -> Result<SessionUrl, ApiError> {
    let plan = plans::find_plan(plan_id).ok_or_else(|| ApiError::bad_request("unknown plan"))?;
    let amount = plans::supporter_amount(&plan, supporter_cents).map_err(ApiError::bad_request)?;
    let stripe = service.stripe.as_ref().ok_or_else(|| {
        ApiError::new(
            503,
            "stripe_not_configured",
            "Stripe test mode is not configured",
        )
    })?;
    if plan.id == "founder_lifetime" {
        let available = service.store.read(|data| {
            plans::founder_slot_available(
                data.founders_sold,
                data.pending_founder_sessions.len() as u64,
            )
        })?;
        if !available {
            return Err(ApiError::conflict(
                "founder_cap_reached",
                "The Founder lifetime relay deal is sold out (500 buyers).",
            ));
        }
    }
    let host = request.header("host").unwrap_or("127.0.0.1");
    let success = format!("http://{host}/checkout");
    let cancel = format!("http://{host}/checkout");
    let session = stripe
        .create_checkout_session(account_id, email, &plan, amount, &success, &cancel)
        .map_err(|message| ApiError::new(502, "stripe_unavailable", message))?;
    if plan.id == "founder_lifetime" {
        let session_id = session.id.clone();
        service.store.with(|data| {
            if !data
                .pending_founder_sessions
                .iter()
                .any(|id| id == &session_id)
            {
                data.pending_founder_sessions.push(session_id);
            }
            Ok(())
        })?;
    }
    Ok(SessionUrl {
        id: session.id,
        url: session.url,
    })
}

pub fn start_trial(
    service: &AccountService,
    account_id: &str,
    token: &str,
) -> Result<entitlement::Entitlement, ApiError> {
    service.store.read(|data| {
        authenticate_by_id(data, account_id, token)
            .map(|_| ())
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))
    })??;
    start_trial_for(service, account_id)
}

/// Start the no-card 30-day trial for an already authenticated account.
pub fn start_trial_for(
    service: &AccountService,
    account_id: &str,
) -> Result<entitlement::Entitlement, ApiError> {
    let now = service.now();
    service.store.with(|data| {
        let account = data
            .accounts
            .iter_mut()
            .find(|account| account.id == account_id)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        if account.plan.is_some() {
            return Err(ApiError::conflict(
                "subscription_exists",
                "This account already has a subscription; the trial is for new accounts.",
            ));
        }
        if account.trial_ends_at.is_none() {
            account.trial_started_at = Some(now);
            account.trial_ends_at = Some(now + plans::TRIAL_DAYS * 86_400);
            account.status = "trialing".to_string();
            account.updated_at = now;
        }
        Ok(entitlement::compute(account, now))
    })
}

fn stripe_webhook(service: &AccountService, request: &Request) -> Response {
    let signature = request.header("stripe-signature");
    match webhooks::handle_webhook(
        &service.store,
        service.stripe.as_ref(),
        signature,
        &request.body,
        service.now(),
    ) {
        Ok(value) => Response::json(200, value.to_string()),
        Err(error) => error_response(error),
    }
}
