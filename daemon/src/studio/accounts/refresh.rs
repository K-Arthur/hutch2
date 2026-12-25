//! Token expiry detection, single-flight refresh and rotated token persistence.

use crate::json::Json;
use crate::studio::publisher::adapter_for_platform_name;
use crate::studio::util::{RouteError, error, format_utc, not_found, parse_utc};
use crate::studio::{StudioService, store};

use super::{compute_expiry, load_token};

const REFRESH_WINDOW_SECONDS: i64 = 300;

pub fn refresh_account(
    service: &StudioService,
    account_id: &str,
    now_epoch: i64,
) -> Result<Json, RouteError> {
    let _refresh = service.lock_refresh();
    let mut accounts = store::load_accounts(&service.app_data)?;
    let index = accounts
        .iter()
        .position(|item| item.get("account_id").and_then(Json::as_str) == Some(account_id))
        .ok_or_else(|| {
            not_found(
                "account_not_found",
                format!("account {account_id} does not exist"),
            )
        })?;
    let account = accounts[index].clone();
    if account.get("reauth_required").and_then(Json::as_bool) == Some(true) {
        return Ok(account_view(service, &account, now_epoch));
    }
    let platform = account.get("platform").and_then(Json::as_str).unwrap_or("");
    let adapter = adapter_for_platform_name(platform)
        .map_err(|err| error(400, "adapter_unavailable", err.message))?;
    let bundle = load_token(service, &account)?.ok_or_else(|| {
        error(
            409,
            "token_missing",
            "account has no stored token to refresh",
        )
    })?;
    let now = format_utc(now_epoch);
    match adapter.refresh_auth(&bundle, service.transport.as_ref()) {
        Ok(mut next) => apply_refresh_success(
            service,
            &mut accounts,
            index,
            &account,
            &mut next,
            &now,
            now_epoch,
        ),
        Err(failure) => Err(apply_refresh_failure(
            service,
            &mut accounts,
            index,
            &failure,
            &now,
        )),
    }
}

fn apply_refresh_success(
    service: &StudioService,
    accounts: &mut [Json],
    index: usize,
    account: &Json,
    next: &mut crate::studio::publisher::TokenBundle,
    now: &str,
    now_epoch: i64,
) -> Result<Json, RouteError> {
    next.expires_at = None;
    next.refresh_expires_at = None;
    let (access, refresh) = compute_expiry(next, now)?;
    let reference = account
        .get("token_ref")
        .and_then(Json::as_str)
        .unwrap_or("");
    service
        .credentials
        .platform_tokens_store(reference, &next.to_secret_string())
        .map_err(|err| error(502, "credential_store_failed", err))?;
    let slot = &mut accounts[index];
    crate::studio::util::set(slot, "access_expires_at", access);
    if !matches!(refresh, Json::Null) {
        crate::studio::util::set(slot, "refresh_expires_at", refresh);
    }
    crate::studio::util::set(slot, "reauth_required", Json::from(false));
    crate::studio::util::set(slot, "last_refresh_at", Json::string(now));
    crate::studio::util::set(slot, "last_refresh_error", Json::Null);
    crate::studio::util::set(slot, "updated_at", Json::string(now));
    store::save_accounts(&service.app_data, accounts)?;
    Ok(account_view(service, &accounts[index], now_epoch))
}

fn apply_refresh_failure(
    service: &StudioService,
    accounts: &mut [Json],
    index: usize,
    failure: &crate::studio::publisher::PublishError,
    now: &str,
) -> RouteError {
    use crate::studio::publisher::PublishErrorKind;
    let message = service.scrub_text(&failure.message);
    let slot = &mut accounts[index];
    if matches!(
        failure.kind,
        PublishErrorKind::AuthRequired
            | PublishErrorKind::Permanent
            | PublishErrorKind::InvalidRequest
    ) {
        crate::studio::util::set(slot, "reauth_required", Json::from(true));
    }
    crate::studio::util::set(slot, "last_refresh_at", Json::string(now));
    crate::studio::util::set(slot, "last_refresh_error", Json::string(message.clone()));
    crate::studio::util::set(slot, "updated_at", Json::string(now));
    let _ = store::save_accounts(&service.app_data, accounts);
    match failure.kind {
        PublishErrorKind::RateLimited => error(429, "rate_limited", message),
        PublishErrorKind::Transient => error(502, "provider_unavailable", message),
        _ => error(502, "refresh_failed", message),
    }
}

pub fn refresh_due_accounts(service: &StudioService, now_epoch: i64) -> Vec<Json> {
    let Ok(accounts) = store::load_accounts(&service.app_data) else {
        return Vec::new();
    };
    let mut events = Vec::new();
    for account in accounts {
        if account.get("reauth_required").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        let Some(account_id) = account.get("account_id").and_then(Json::as_str) else {
            continue;
        };
        let present = account
            .get("token_ref")
            .and_then(Json::as_str)
            .and_then(|reference| service.credentials.platform_tokens_present(reference).ok())
            .unwrap_or(false);
        if present && needs_refresh(&account, now_epoch) {
            let outcome = refresh_account(service, account_id, now_epoch);
            events.push(Json::object(vec![
                ("kind", Json::string("account_refresh")),
                ("account_id", Json::string(account_id)),
                ("ok", Json::from(outcome.is_ok())),
            ]));
        }
    }
    events
}

pub(super) fn needs_refresh(account: &Json, now_epoch: i64) -> bool {
    let Some(expires) = account
        .get("access_expires_at")
        .and_then(Json::as_str)
        .and_then(|value| parse_utc(value).ok())
    else {
        return false;
    };
    expires - now_epoch <= REFRESH_WINDOW_SECONDS
}

pub(super) fn account_view(service: &StudioService, account: &Json, now_epoch: i64) -> Json {
    let token_present = account
        .get("token_ref")
        .and_then(Json::as_str)
        .and_then(|reference| service.credentials.platform_tokens_present(reference).ok())
        .unwrap_or(false);
    let mut view = account.clone();
    let state = expiry_state(account, now_epoch, token_present);
    if let Json::Object(entries) = &mut view {
        entries.retain(|(key, _)| !matches!(key.as_str(), "token_ref" | "last_refresh_error"));
        entries.push(("token_present".to_string(), Json::from(token_present)));
        entries.push(("expiry_state".to_string(), Json::string(state)));
        entries.push((
            "needs_refresh".to_string(),
            Json::from(needs_refresh(account, now_epoch)),
        ));
    }
    view
}

pub(super) fn expiry_state(account: &Json, now_epoch: i64, token_present: bool) -> &'static str {
    if account.get("reauth_required").and_then(Json::as_bool) == Some(true) {
        return "reauth_required";
    }
    if !token_present {
        return "not_stored";
    }
    if let Some(refresh) = account
        .get("refresh_expires_at")
        .and_then(Json::as_str)
        .and_then(|value| parse_utc(value).ok())
        && refresh <= now_epoch
    {
        return "expired";
    }
    match account
        .get("access_expires_at")
        .and_then(Json::as_str)
        .and_then(|value| parse_utc(value).ok())
    {
        Some(epoch) if epoch <= now_epoch => "expired",
        Some(epoch) if epoch - now_epoch <= REFRESH_WINDOW_SECONDS => "expiring",
        Some(_) => "valid",
        None => "valid",
    }
}

pub fn now_epoch() -> Result<i64, RouteError> {
    parse_utc(&crate::time::now_rfc3339()).map_err(|message| error(500, "clock_error", message))
}
