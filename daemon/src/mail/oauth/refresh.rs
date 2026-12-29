//! Access-token refresh with a per-account single-flight lock and rotation
//! persistence before the account record changes.

use crate::json::Json;

use super::super::accounts;
use super::super::apps;
use super::super::credentials::{self, OAuthTokens};
use super::super::profile;
use super::super::service::MailService;
use super::super::types::{MailError, MailResult};
use super::super::util;
use super::flow::{parse_token_doc, post_form};

const REFRESH_SKEW_SECONDS: u64 = 60;

fn needs_refresh(expires_at: &str) -> bool {
    match crate::time::duration_until(expires_at) {
        Some(left) => left.as_secs() <= REFRESH_SKEW_SECONDS,
        None => true,
    }
}

/// Return a valid access token for an account, refreshing under a per-account
/// single-flight lock when needed. Rotation is persisted before the account
/// record is updated.
pub fn ensure_tokens(service: &MailService, account: &Json) -> MailResult<OAuthTokens> {
    let account_id = account.get("id").and_then(Json::as_str).unwrap_or("");
    let tokens = load_required(service, account_id)?;
    if !needs_refresh(&tokens.expires_at) {
        return Ok(tokens);
    }
    let lock = service.refresh_lock(account_id);
    let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    let current = load_required(service, account_id)?;
    if !needs_refresh(&current.expires_at) {
        return Ok(current);
    }
    refresh(service, account_id, account, &current)
}

fn load_required(service: &MailService, account_id: &str) -> MailResult<OAuthTokens> {
    credentials::load_tokens(&*service.credentials, account_id)?.ok_or_else(|| {
        MailError::conflict(
            "credential_missing",
            "the OAuth token is not in the OS keychain; reconnect the account",
        )
    })
}

fn refresh(
    service: &MailService,
    account_id: &str,
    account: &Json,
    current: &OAuthTokens,
) -> MailResult<OAuthTokens> {
    let provider = profile::resolve_account_provider(account).ok_or_else(|| {
        MailError::new(500, "account_provider_missing", "account has no provider")
    })?;
    let profile = profile::oauth_profile(provider)
        .ok_or_else(|| MailError::new(400, "invalid_provider", "provider does not use OAuth"))?;
    let refresh_token = current.refresh_token.clone().ok_or_else(|| {
        fail_refresh(
            service,
            account_id,
            "auth_expired",
            "no refresh token is stored; reconnect the account",
        )
    })?;
    let app = apps::resolve_app(&*service.credentials, provider)?.ok_or_else(|| {
        fail_refresh(
            service,
            account_id,
            "auth_expired",
            "no OAuth client is configured for this provider",
        )
    })?;
    let body = refresh_body(&app, &refresh_token, &current.scopes);
    let (status, text) = match post_form(&*service.transport, profile.token_url, &body) {
        Ok(reply) => reply,
        Err(error) => {
            accounts::record_provider_error(service, account_id, &error, Some("offline"));
            return Err(error);
        }
    };
    let tokens =
        parse_refreshed_tokens(service, account_id, status, &text, current, &refresh_token)?;
    apply_refreshed(service, account_id, provider, &tokens)?;
    Ok(tokens)
}

fn parse_refreshed_tokens(
    service: &MailService,
    account_id: &str,
    status: u16,
    text: &str,
    current: &OAuthTokens,
    refresh_token: &str,
) -> MailResult<OAuthTokens> {
    if status == 429 || status >= 500 {
        let mapped = if status == 429 {
            MailError::new(
                429,
                "rate_limited",
                "the token endpoint rate limited the refresh",
            )
        } else {
            MailError::provider(
                "provider_unavailable",
                format!("token refresh returned HTTP {status}"),
            )
        }
        .retryable(true);
        accounts::record_provider_error(service, account_id, &mapped, Some("offline"));
        return Err(mapped);
    }
    let doc = crate::json::parse(text)
        .map_err(|_| MailError::new(502, "provider_bad_response", "refresh returned no JSON"));
    let parsed = doc.and_then(|doc| {
        if status != 200 {
            return Err(token_error(&doc));
        }
        let mut tokens = parse_token_doc(&doc, &current.scopes)?;
        if tokens.refresh_token.is_none() {
            tokens.refresh_token = Some(refresh_token.to_string());
        }
        Ok(tokens)
    });
    parsed.map_err(|error| {
        let code = if error.code == "oauth_denied" {
            "auth_expired"
        } else {
            "token_refresh_failed"
        };
        let mapped = MailError::new(409, code, error.message);
        accounts::record_provider_error(service, account_id, &mapped, Some("expired"));
        mapped
    })
}

fn refresh_body(app: &apps::AppCredentials, refresh_token: &str, scopes: &[String]) -> String {
    let scope_text = scopes.join(" ");
    let mut pairs: Vec<(&str, &str)> = vec![
        ("client_id", &app.client_id),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ];
    if let Some(secret) = &app.client_secret {
        pairs.push(("client_secret", secret));
    }
    if !scope_text.is_empty() {
        pairs.push(("scope", &scope_text));
    }
    crate::subscription::encoding::form(&pairs)
}

fn token_error(doc: &Json) -> MailError {
    let code = doc.get("error").and_then(Json::as_str).unwrap_or("");
    let reason = ["error_description", "error", "error_message"]
        .iter()
        .find_map(|key| doc.get(key).and_then(Json::as_str))
        .unwrap_or("refresh was refused");
    let mapped = match code {
        "invalid_grant" | "interaction_required" | "consent_required" | "login_required" => {
            "oauth_denied"
        }
        _ => "oauth_rejected",
    };
    MailError::new(400, mapped, reason.chars().take(200).collect::<String>())
}

fn apply_refreshed(
    service: &MailService,
    account_id: &str,
    provider: super::super::types::ProviderKind,
    tokens: &OAuthTokens,
) -> MailResult<()> {
    credentials::store_tokens(&*service.credentials, account_id, tokens)?;
    let capabilities = profile::capabilities_for(provider, &tokens.scopes);
    let account_status = if accounts::missing_core_scopes(provider, &tokens.scopes).is_empty() {
        "connected"
    } else {
        "permission_denied"
    };
    let saved = accounts::set_account_fields(service, account_id, |item| {
        accounts::set(item, "scopes_granted", util::str_array(&tokens.scopes));
        accounts::set(item, "capabilities", capabilities.to_json());
        accounts::set(item, "status", Json::string(account_status));
        accounts::set(item, "last_error", Json::Null);
        accounts::set(
            item,
            "last_checked_at",
            Json::string(crate::time::now_rfc3339()),
        );
    })?;
    service.emit("mail.account.state", accounts::status_event(&saved));
    Ok(())
}

fn fail_refresh(service: &MailService, account_id: &str, code: &str, message: &str) -> MailError {
    let error = MailError::new(409, code, message);
    accounts::record_provider_error(service, account_id, &error, Some("expired"));
    error
}
