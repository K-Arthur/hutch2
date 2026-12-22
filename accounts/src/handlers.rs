//! HTTP route dispatch for accounts, checkout, webhooks, devices and sync.

use crate::entitlement;
use crate::html;
use crate::http::{Request, Response};
use crate::plans;
use crate::server::AccountService;
use crate::store::{self, ApiError, authenticate_by_id, authenticate_by_id_mut};
use crate::webhooks;

pub fn route(service: &AccountService, request: &Request) -> Response {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/healthz") => Response::text(200, "ok\n"),
        ("GET", "/") | ("GET", "/checkout") => Response::html(200, html::checkout_page()),
        ("GET", "/plans") => Response::json(200, plans_json()),
        ("POST", "/v1/accounts") => create_account(service, request),
        ("POST", "/web/signup") => web_signup(service, request),
        ("GET", "/account") => account_page(service, request),
        ("POST", "/web/checkout") => web_checkout(service, request),
        ("POST", "/web/trial") => web_trial(service, request),
        ("POST", "/v1/stripe/webhook") => stripe_webhook(service, request),
        _ => {
            if let Some(response) = crate::handlers_accounts::route(service, request) {
                return response;
            }
            Response::text(404, "not found\n")
        }
    }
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
    service.store.with(move |data| {
        data.accounts.push(account);
        Ok(())
    })?;
    Ok((id, token, referral))
}

fn web_signup(service: &AccountService, request: &Request) -> Response {
    let pairs = html::form_pairs(&request.query, &request.body_text());
    let email = pairs
        .iter()
        .find(|(key, _)| key == "email")
        .map(|(_, value)| value.as_str())
        .unwrap_or("");
    match create_account_record(service, email) {
        Ok((account_id, token, _)) => Response::redirect(
            303,
            format!("/account?account_id={account_id}&token={token}"),
        ),
        Err(error) => Response::html(
            error.status,
            format!(
                "<!doctype html><title>Signup refused</title><p>{}</p>",
                escape(&error.message)
            ),
        ),
    }
}

fn account_page(service: &AccountService, request: &Request) -> Response {
    let pairs = html::form_pairs(&request.query, "");
    let account_id = field(&pairs, "account_id");
    let token = field(&pairs, "token");
    let found = service.store.read(|data| {
        authenticate_by_id(data, &account_id, &token).map(|account| {
            let entitlement = entitlement::compute(account, service.now());
            (account.email.clone(), entitlement)
        })
    });
    match found {
        Ok(Some((email, entitlement))) => {
            let json = serde_json::to_string(&entitlement).unwrap_or_else(|_| "{}".to_string());
            Response::html(200, html::account_page(&account_id, &email, &token, &json))
        }
        Ok(None) => Response::html(
            401,
            "<!doctype html><title>Not signed in</title><p>Not signed in.</p>",
        ),
        Err(error) => error_response(error),
    }
}

fn web_checkout(service: &AccountService, request: &Request) -> Response {
    let pairs = html::form_pairs(&request.query, &request.body_text());
    let account_id = field(&pairs, "account_id");
    let token = field(&pairs, "token");
    let plan_id = field(&pairs, "plan");
    let supporter = field(&pairs, "supporter_amount_cents").parse::<u64>().ok();
    match start_checkout(service, request, &account_id, &token, &plan_id, supporter) {
        Ok(session) => Response::redirect(303, session.url),
        Err(error) => Response::html(
            error.status,
            format!(
                "<!doctype html><title>Checkout refused</title><p>{}</p>",
                escape(&error.message)
            ),
        ),
    }
}

fn web_trial(service: &AccountService, request: &Request) -> Response {
    let pairs = html::form_pairs(&request.query, &request.body_text());
    let account_id = field(&pairs, "account_id");
    let token = field(&pairs, "token");
    match start_trial(service, &account_id, &token) {
        Ok(_) => Response::redirect(
            303,
            format!("/account?account_id={account_id}&token={token}"),
        ),
        Err(error) => Response::html(
            error.status,
            format!(
                "<!doctype html><title>Trial refused</title><p>{}</p>",
                escape(&error.message)
            ),
        ),
    }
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
    let plan = plans::find_plan(plan_id).ok_or_else(|| ApiError::bad_request("unknown plan"))?;
    let amount = plans::supporter_amount(&plan, supporter_cents).map_err(ApiError::bad_request)?;
    let stripe = service.stripe.as_ref().ok_or_else(|| {
        ApiError::new(
            503,
            "stripe_not_configured",
            "Stripe test mode is not configured",
        )
    })?;
    let (account_id_owned, email) = service.store.read(|data| {
        let account = authenticate_by_id(data, account_id, token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        Ok((account.id.clone(), account.email.clone()))
    })??;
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
        .create_checkout_session(&account_id_owned, &email, &plan, amount, &success, &cancel)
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
    let now = service.now();
    service.store.with(|data| {
        let account = authenticate_by_id_mut(data, account_id, token)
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

pub fn field(pairs: &[(String, String)], name: &str) -> String {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
