//! Connected social account records and token lifecycle. Only a keychain
//! reference is written to `<app-data>/studio/accounts.json`; secret token
//! bundles stay in `CredentialStore` through the allowlisted
//! `platform_tokens.*` operations. Expiry is detected on every read and on the
//! scheduler tick; refresh rotates the refresh token and persists it before the
//! account record is updated.

use crate::json::Json;
use crate::studio::publisher::TokenBundle;
use crate::studio::util::{
    RouteError, add_seconds, bad_request, conflict, error, next_id, not_found, optional_string,
    parse_utc, reject_unknown, valid_id,
};
use crate::studio::{StudioService, model, store};

mod disconnect;
mod refresh;
pub use disconnect::disconnect_account;
pub use refresh::{now_epoch, refresh_account, refresh_due_accounts};

const ACCOUNT_PLATFORMS: [&str; 6] = ["youtube", "instagram", "tiktok", "x", "linkedin", "bluesky"];
const DEFAULT_ACCESS_TTL: u64 = 3600;

pub fn list_accounts(service: &StudioService) -> Result<Vec<Json>, RouteError> {
    let accounts = store::load_accounts(&service.app_data)?;
    let now_epoch = refresh::now_epoch()?;
    Ok(accounts
        .iter()
        .map(|account| refresh::account_view(service, account, now_epoch))
        .collect())
}

pub fn upsert_account(service: &StudioService, body: &Json) -> Result<Json, RouteError> {
    reject_unknown(
        body,
        &[
            "platform",
            "account_id",
            "label",
            "handle",
            "external_account_id",
            "token_ref",
            "tokens",
        ],
        "account connect",
    )?;
    let (platform, account_id) = account_identity(body)?;
    let token_ref = resolve_token_ref(service, body, &platform, &account_id)?;
    let now = crate::time::now_rfc3339();
    let (access, refresh, token_external) = store_token_input(service, body, &token_ref, &now)?;
    let (label, handle, external) = account_details(body, &account_id, token_external)?;
    let mut accounts = store::load_accounts(&service.app_data)?;
    let created_at = accounts
        .iter()
        .find(|item| item.get("account_id").and_then(Json::as_str) == Some(&account_id))
        .and_then(|item| item.get("created_at").and_then(Json::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| now.clone());
    let record = Json::object(vec![
        ("account_id", Json::string(&account_id)),
        ("platform", Json::string(&platform)),
        ("label", Json::string(label)),
        ("handle", Json::from(handle)),
        ("external_account_id", Json::from(external)),
        ("token_ref", Json::string(&token_ref)),
        ("access_expires_at", access),
        ("refresh_expires_at", refresh),
        ("reauth_required", Json::from(false)),
        ("last_refresh_at", Json::Null),
        ("last_refresh_error", Json::Null),
        ("created_at", Json::string(created_at)),
        ("updated_at", Json::string(&now)),
    ]);
    upsert_record(&mut accounts, record, &platform)?;
    store::save_accounts(&service.app_data, &accounts)?;
    let saved = accounts
        .iter()
        .find(|item| item.get("account_id").and_then(Json::as_str) == Some(&account_id))
        .cloned()
        .unwrap_or(Json::Null);
    Ok(refresh::account_view(
        service,
        &saved,
        refresh::now_epoch()?,
    ))
}

fn account_identity(body: &Json) -> Result<(String, String), RouteError> {
    let platform = optional_string(body, "platform", "account")?
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !ACCOUNT_PLATFORMS.contains(&platform.as_str()) {
        return Err(bad_request(
            "invalid_platform",
            "platform must be youtube, instagram, tiktok, x, linkedin or bluesky",
        ));
    }
    let account_id = optional_string(body, "account_id", "account")?
        .ok_or_else(|| bad_request("invalid_field", "account_id is required"))?;
    if !valid_id(&account_id) || matches!(account_id.as_str(), "oauth_app" | "staging") {
        return Err(bad_request(
            "invalid_field",
            "account_id is malformed or reserved",
        ));
    }
    Ok((platform, account_id))
}

fn store_token_input(
    service: &StudioService,
    body: &Json,
    token_ref: &str,
    now: &str,
) -> Result<(Json, Json, Option<String>), RouteError> {
    let Some(tokens) = body
        .get("tokens")
        .filter(|value| !matches!(value, Json::Null))
    else {
        return Ok((Json::Null, Json::Null, None));
    };
    if tokens.as_object().is_none() {
        return Err(bad_request("invalid_field", "tokens must be an object"));
    }
    let mut bundle = TokenBundle::parse_secret(&tokens.to_string())?;
    let (access, refresh) = compute_expiry(&mut bundle, now)?;
    let external = bundle.external_account_id.clone();
    service
        .credentials
        .platform_tokens_store(token_ref, &bundle.to_secret_string())
        .map_err(|err| error(502, "credential_store_failed", err))?;
    Ok((access, refresh, external))
}

fn account_details(
    body: &Json,
    account_id: &str,
    token_external: Option<String>,
) -> Result<(String, Option<String>, Option<String>), RouteError> {
    let label =
        optional_string(body, "label", "account")?.unwrap_or_else(|| account_id.to_string());
    let handle = optional_string(body, "handle", "account")?;
    let external = optional_string(body, "external_account_id", "account")?.or(token_external);
    Ok((label, handle, external))
}

fn upsert_record(accounts: &mut Vec<Json>, record: Json, platform: &str) -> Result<(), RouteError> {
    let account_id = record
        .get("account_id")
        .and_then(Json::as_str)
        .unwrap_or("");
    if let Some(existing) = accounts
        .iter_mut()
        .find(|item| item.get("account_id").and_then(Json::as_str) == Some(account_id))
    {
        if existing.get("platform").and_then(Json::as_str) != Some(platform) {
            return Err(conflict(
                "account_platform_mismatch",
                "an account id cannot switch platforms; remove it first",
            ));
        }
        *existing = record;
    } else {
        accounts.push(record);
    }
    Ok(())
}

fn resolve_token_ref(
    service: &StudioService,
    body: &Json,
    platform: &str,
    account_id: &str,
) -> Result<String, RouteError> {
    if let Some(reference) = optional_string(body, "token_ref", "account")? {
        service
            .credentials
            .platform_tokens_present(&reference)
            .map_err(|err| bad_request("invalid_token_ref", err))?;
        return Ok(reference);
    }
    Ok(format!("keychain:hutch/{platform}/{account_id}"))
}

fn compute_expiry(bundle: &mut TokenBundle, now: &str) -> Result<(Json, Json), RouteError> {
    let access = if let Some(existing) = &bundle.expires_at {
        parse_utc(existing)
            .map_err(|_| bad_request("invalid_field", "tokens.expires_at must be RFC3339 UTC"))?;
        Json::string(existing.clone())
    } else if let Some(seconds) = bundle.expires_in {
        Json::string(
            add_seconds(now, seconds)
                .ok_or_else(|| bad_request("invalid_field", "tokens.expires_in is out of range"))?,
        )
    } else {
        Json::string(add_seconds(now, DEFAULT_ACCESS_TTL).unwrap_or_else(|| now.to_string()))
    };
    let refresh = if let Some(existing) = &bundle.refresh_expires_at {
        parse_utc(existing).map_err(|_| {
            bad_request(
                "invalid_field",
                "tokens.refresh_expires_at must be RFC3339 UTC",
            )
        })?;
        Json::string(existing.clone())
    } else if let Some(seconds) = bundle.refresh_expires_in {
        Json::string(add_seconds(now, seconds).ok_or_else(|| {
            bad_request("invalid_field", "tokens.refresh_expires_in is out of range")
        })?)
    } else {
        Json::Null
    };
    bundle.expires_at = access.as_str().map(str::to_string);
    bundle.refresh_expires_at = refresh.as_str().map(str::to_string);
    Ok((access, refresh))
}

pub fn delete_account(service: &StudioService, account_id: &str) -> Result<Json, RouteError> {
    let mut accounts = store::load_accounts(&service.app_data)?;
    let Some(index) = accounts
        .iter()
        .position(|item| item.get("account_id").and_then(Json::as_str) == Some(account_id))
    else {
        return Err(not_found(
            "account_not_found",
            format!("account {account_id} does not exist"),
        ));
    };
    let removed = accounts.remove(index);
    let mut token_removed = false;
    if let Some(reference) = removed.get("token_ref").and_then(Json::as_str) {
        token_removed = service
            .credentials
            .platform_tokens_remove(reference)
            .map_err(|err| error(502, "credential_store_failed", err))?;
    }
    store::save_accounts(&service.app_data, &accounts)?;
    Ok(Json::object(vec![
        ("removed", Json::from(true)),
        ("account_id", Json::string(account_id)),
        ("token_removed", Json::from(token_removed)),
    ]))
}

pub fn find_account(service: &StudioService, account_id: &str) -> Result<Json, RouteError> {
    store::load_accounts(&service.app_data)?
        .into_iter()
        .find(|item| item.get("account_id").and_then(Json::as_str) == Some(account_id))
        .ok_or_else(|| {
            not_found(
                "account_not_found",
                format!("account {account_id} does not exist"),
            )
        })
}

/// Refresh an expiring/expired access token before a publish attempt when the
/// account has a refresh token. A transient provider failure leaves the
/// account connectable for the next retry instead of forcing a re-login.
pub fn ensure_fresh_for_publish(
    service: &StudioService,
    account_id: &str,
    now_epoch: i64,
) -> Result<Json, RouteError> {
    let account = find_account(service, account_id)?;
    if account.get("reauth_required").and_then(Json::as_bool) == Some(true)
        || !refresh::needs_refresh(&account, now_epoch)
    {
        return Ok(account);
    }
    let Some(token) = load_token(service, &account)? else {
        return Ok(account);
    };
    if token
        .refresh_token
        .as_deref()
        .is_none_or(|value| value.is_empty())
    {
        return Ok(account);
    }
    refresh_account(service, account_id, now_epoch)?;
    find_account(service, account_id)
}

pub fn load_token(
    service: &StudioService,
    account: &Json,
) -> Result<Option<TokenBundle>, RouteError> {
    if account.get("reauth_required").and_then(Json::as_bool) == Some(true) {
        return Ok(None);
    }
    let Some(reference) = account.get("token_ref").and_then(Json::as_str) else {
        return Ok(None);
    };
    let present = service
        .credentials
        .platform_tokens_present(reference)
        .map_err(|err| error(502, "credential_store_failed", err))?;
    if !present {
        return Ok(None);
    }
    let raw = service
        .credentials
        .platform_tokens_resolve(reference)
        .map_err(|err| error(502, "credential_store_failed", err))?;
    TokenBundle::parse_secret(&raw).map(Some)
}

pub fn mark_reauth(service: &StudioService, account_id: &str, message: &str, now: &str) {
    let Ok(mut accounts) = store::load_accounts(&service.app_data) else {
        return;
    };
    let scrubbed = service.scrub_text(message);
    if let Some(account) = accounts
        .iter_mut()
        .find(|item| item.get("account_id").and_then(Json::as_str) == Some(account_id))
    {
        crate::studio::util::set(account, "reauth_required", Json::from(true));
        crate::studio::util::set(account, "last_refresh_error", Json::string(scrubbed));
        crate::studio::util::set(account, "updated_at", Json::string(now));
        let _ = store::save_accounts(&service.app_data, &accounts);
    }
}

pub fn account_id_for_token(account: &Json) -> String {
    account
        .get("account_id")
        .and_then(Json::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| next_id("acct"))
}

/// Used by the overview/UI to explain the approval gate without secrets.
pub fn gate_summary(plan: &Json) -> Json {
    let auto = plan.get("auto_publish").cloned().unwrap_or(Json::Null);
    let model = model::SCHEMA_VERSION;
    Json::object(vec![
        ("plan_schema", Json::string(model)),
        ("auto_publish", auto),
    ])
}
