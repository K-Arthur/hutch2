//! Account-scoped routes: entitlement, devices, referrals and encrypted sync.

use serde_json::Value;

use crate::entitlement;
use crate::http::{Request, Response};
use crate::server::AccountService;
use crate::store::{
    self, ApiError, SyncBlob, authenticate_by_id, authenticate_by_id_mut, register_device,
    remove_device,
};

pub fn route(service: &AccountService, request: &Request) -> Option<Response> {
    let parts: Vec<&str> = request
        .path
        .trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() >= 4 && parts[0] == "v1" && parts[1] == "accounts" {
        return Some(account_route(service, request, &parts));
    }
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "sync" {
        return Some(match request.method.as_str() {
            "GET" => respond(sync_get(service, request, parts[2])),
            "POST" => respond(sync_put(service, request, parts[2])),
            _ => Response::text(405, "method not allowed\n"),
        });
    }
    None
}

fn account_route(service: &AccountService, request: &Request, parts: &[&str]) -> Response {
    let account_id = parts[2];
    match (request.method.as_str(), parts[3..].join("/").as_str()) {
        ("GET", "entitlement") => respond(entitlement_view(service, request, account_id)),
        ("POST", "trial") => respond(trial(service, request, account_id)),
        ("POST", "student/reverify") => respond(reverify_student(service, request, account_id)),
        ("POST", "checkout") => respond(checkout(service, request, account_id)),
        ("GET", "referral") => respond(referral_view(service, request, account_id)),
        ("POST", "referrals/redeem") => respond(redeem_referral(service, request, account_id)),
        ("POST", "devices") => respond(add_device(service, request, account_id)),
        ("DELETE", path) if path.starts_with("devices/") => {
            let device_id = path.trim_start_matches("devices/");
            respond(delete_device(service, request, account_id, device_id))
        }
        _ => Response::text(404, "not found\n"),
    }
}

fn respond(result: Result<Value, ApiError>) -> Response {
    match result {
        Ok(value) => Response::json(200, value.to_string()),
        Err(error) => Response::json(error.status, error.to_json()),
    }
}

fn bearer(request: &Request) -> Result<String, ApiError> {
    let header = request
        .header("authorization")
        .ok_or_else(|| ApiError::unauthorized("an account token is required"))?;
    let token = header
        .strip_prefix("Bearer ")
        .ok_or_else(|| ApiError::unauthorized("an account token is required"))?;
    if token.is_empty() {
        return Err(ApiError::unauthorized("an account token is required"));
    }
    Ok(token.to_string())
}

fn json_body(request: &Request) -> Result<Value, ApiError> {
    serde_json::from_slice(&request.body)
        .map_err(|_| ApiError::bad_request("the body must be JSON"))
}

fn entitlement_view(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    service.store.read(|data| {
        let account = authenticate_by_id(data, account_id, &token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        let entitlement = entitlement::compute(account, service.now());
        Ok(serde_json::json!({
            "account_id": account.id,
            "email": account.email,
            "entitlement": entitlement,
        }))
    })?
}

fn trial(service: &AccountService, request: &Request, account_id: &str) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let entitlement = crate::handlers::start_trial(service, account_id, &token)?;
    Ok(serde_json::json!({"entitlement": entitlement}))
}

fn reverify_student(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let now = service.now();
    service.store.with(|data| {
        let account = authenticate_by_id_mut(data, account_id, &token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        if account.plan.as_deref() != Some("student_monthly") {
            return Err(ApiError::conflict(
                "not_a_student_plan",
                "Annual student re-verification applies only to the student relay plan.",
            ));
        }
        account.student_verified_at = Some(now);
        account.student_verified_until = Some(now + 365 * 86_400);
        account.updated_at = now;
        let entitlement = entitlement::compute(account, now);
        Ok(serde_json::json!({"entitlement": entitlement}))
    })
}

fn checkout(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let body = json_body(request)?;
    let plan = body
        .get("plan")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("plan is required"))?;
    let supporter = body.get("supporter_amount_cents").and_then(Value::as_u64);
    let session =
        crate::handlers::start_checkout(service, request, account_id, &token, plan, supporter)?;
    Ok(serde_json::json!({
        "session_id": session.id,
        "checkout_url": session.url,
        "plan": plan,
        "price_label": crate::plans::price_label(Some(plan)),
    }))
}

fn add_device(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let body = json_body(request)?;
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or("");
    let device_id = body.get("device_id").and_then(Value::as_str).unwrap_or("");
    let name = body.get("name").and_then(Value::as_str).unwrap_or("");
    let now = service.now();
    service.store.with(|data| {
        let account = authenticate_by_id_mut(data, account_id, &token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        register_device(account, kind, device_id, name, now)?;
        account.updated_at = now;
        let entitlement = entitlement::compute(account, now);
        Ok(serde_json::json!({
            "registered": true,
            "household": entitlement.household,
            "entitlement": entitlement,
        }))
    })
}

fn delete_device(
    service: &AccountService,
    request: &Request,
    account_id: &str,
    device_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let now = service.now();
    service.store.with(|data| {
        let account = authenticate_by_id_mut(data, account_id, &token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        let removed = remove_device(account, device_id);
        account.updated_at = now;
        let entitlement = entitlement::compute(account, now);
        Ok(serde_json::json!({
            "removed": removed,
            "household": entitlement.household,
        }))
    })
}

fn referral_view(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let year = store::year_key(service.now());
    service.store.read(|data| {
        let account = authenticate_by_id(data, account_id, &token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        let earned = account.referral_months.get(&year).copied().unwrap_or(0);
        Ok(serde_json::json!({
            "code": account.referral_code,
            "earned_months_this_year": earned,
            "max_months_per_year": crate::plans::REFERRAL_MAX_MONTHS_PER_YEAR,
        }))
    })?
}

fn redeem_referral(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let body = json_body(request)?;
    let code = body
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let now = service.now();
    service.store.with(|data| {
        let redeemer = data
            .accounts
            .iter()
            .position(|account| {
                account.id == account_id && authenticate_by_id(data, account_id, &token).is_some()
            })
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        if data.accounts[redeemer].referred_by.is_some() {
            return Err(ApiError::conflict(
                "referral_already_used",
                "This account has already used a referral code.",
            ));
        }
        let referrer = data
            .accounts
            .iter()
            .position(|account| account.referral_code == code)
            .ok_or_else(|| ApiError::not_found("That referral code was not found."))?;
        if referrer == redeemer {
            return Err(ApiError::bad_request("An account cannot refer itself."));
        }
        let referrer_id = data.accounts[referrer].id.clone();
        let give = store::award_referral_month(&mut data.accounts[referrer], now);
        let get = store::award_referral_month(&mut data.accounts[redeemer], now);
        data.accounts[redeemer].referred_by = Some(referrer_id);
        data.accounts[redeemer].updated_at = now;
        Ok(serde_json::json!({
            "referrer_earned_month": give,
            "referred_earned_month": get,
            "max_months_per_year": crate::plans::REFERRAL_MAX_MONTHS_PER_YEAR,
            "note": "Give a month, get a month, up to 6 earned months per account per year.",
        }))
    })
}

fn sync_put(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let body = json_body(request)?;
    let ciphertext = body
        .get("ciphertext")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && text.len() <= 1_800_000)
        .ok_or_else(|| ApiError::bad_request("sync ciphertext is required and must be bounded"))?
        .to_string();
    let now = service.now();
    service.store.with(|data| {
        let account = authenticate_by_id(data, account_id, &token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        let entitlement = entitlement::compute(account, now);
        if !entitlement.sync_enabled {
            return Err(ApiError::new(
                402,
                "subscription_inactive",
                "Relay + Sync is stopped. Renew to sync; everything local keeps working.",
            ));
        }
        data.sync_blobs.insert(
            account_id.to_string(),
            SyncBlob {
                ciphertext,
                updated_at: now,
            },
        );
        Ok(serde_json::json!({"stored": true, "updated_at": now}))
    })
}

fn sync_get(
    service: &AccountService,
    request: &Request,
    account_id: &str,
) -> Result<Value, ApiError> {
    let token = bearer(request)?;
    let now = service.now();
    service.store.read(|data| {
        let account = authenticate_by_id(data, account_id, &token)
            .ok_or_else(|| ApiError::unauthorized("the account or token is wrong"))?;
        let entitlement = entitlement::compute(account, now);
        if !entitlement.sync_enabled {
            return Err(ApiError::new(
                402,
                "subscription_inactive",
                "Relay + Sync is stopped. Renew to sync; everything local keeps working.",
            ));
        }
        let blob = data
            .sync_blobs
            .get(account_id)
            .ok_or_else(|| ApiError::not_found("no encrypted sync bundle has been stored yet"))?;
        Ok(serde_json::json!({
            "ciphertext": blob.ciphertext,
            "updated_at": blob.updated_at,
        }))
    })?
}
