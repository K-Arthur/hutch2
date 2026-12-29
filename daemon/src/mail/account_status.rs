//! Account status, OAuth success bookkeeping, error recording and the test
//! route. Secrets stay in the keychain; error messages are scrubbed.

use crate::json::Json;

use super::credentials::{OAuthTokens, credential_present};
use super::profile;
use super::service::MailService;
use super::store;
use super::types::{Capabilities, MailError, MailResult, ProviderKind};
use super::util;

pub fn view(
    credentials: &dyn crate::provider::credentials::CredentialStore,
    account: &Json,
) -> Json {
    let provider = profile::resolve_account_provider(account).unwrap_or(ProviderKind::ImapSmtp);
    let mut view = account.clone();
    set(&mut view, "provider_label", Json::string(provider.label()));
    set(&mut view, "auth_kind", Json::string(provider.auth_kind()));
    set(
        &mut view,
        "credential_present",
        Json::from(credential_present(credentials, account)),
    );
    view
}

pub fn list_json(service: &MailService) -> MailResult<Json> {
    let (accounts, default_id) = super::accounts::load_doc(service)?;
    let views = accounts
        .iter()
        .map(|account| view(&*service.credentials, account))
        .collect();
    Ok(Json::object(vec![
        ("accounts", Json::Array(views)),
        ("default_account_id", Json::from(default_id)),
    ]))
}

pub fn status_event(account: &Json) -> Json {
    Json::object(vec![
        (
            "account_id",
            Json::string(account.get("id").and_then(Json::as_str).unwrap_or("")),
        ),
        (
            "status",
            Json::string(
                account
                    .get("status")
                    .and_then(Json::as_str)
                    .unwrap_or("failed"),
            ),
        ),
        (
            "is_default",
            Json::from(
                account
                    .get("is_default")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
            ),
        ),
    ])
}

pub fn set(item: &mut Json, key: &str, value: Json) {
    if let Json::Object(entries) = item {
        if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
            entry.1 = value;
        } else {
            entries.push((key.to_string(), value));
        }
    }
}

pub fn set_account_fields<F>(service: &MailService, account_id: &str, change: F) -> MailResult<Json>
where
    F: FnOnce(&mut Json),
{
    super::accounts::mutate(service, |accounts, _| {
        let account = store::find_item_mut(accounts, "id", account_id).ok_or_else(|| {
            MailError::not_found(
                "account_not_found",
                format!("email account {account_id} does not exist"),
            )
        })?;
        change(account);
        set(
            account,
            "updated_at",
            Json::string(crate::time::now_rfc3339()),
        );
        Ok(account_id.to_string())
    })
}

pub fn missing_core_scopes(provider: ProviderKind, scopes: &[String]) -> Vec<&'static str> {
    let has = |suffix: &str| {
        scopes.iter().any(|granted| {
            granted.eq_ignore_ascii_case(suffix) || granted.ends_with(&format!("/{suffix}"))
        })
    };
    match provider {
        ProviderKind::Gmail => {
            let full = scopes
                .iter()
                .any(|granted| granted.eq_ignore_ascii_case("https://mail.google.com/"));
            let modify = has("gmail.modify") || full;
            let mut missing = Vec::new();
            if !(has("gmail.readonly") || modify) {
                missing.push(profile::GMAIL_READONLY);
            }
            if !(has("gmail.compose") || modify) {
                missing.push(profile::GMAIL_COMPOSE);
            }
            missing
        }
        ProviderKind::Microsoft365 => {
            let mut missing = Vec::new();
            if !(has("Mail.Read") || has("Mail.ReadWrite")) {
                missing.push(profile::MS_MAIL_READ);
            }
            if !has("Mail.Send") {
                missing.push(profile::MS_MAIL_SEND);
            }
            missing
        }
        ProviderKind::ImapSmtp => Vec::new(),
    }
}

pub fn update_oauth_success(
    service: &MailService,
    account_id: &str,
    tokens: &OAuthTokens,
    email: Option<String>,
) -> MailResult<Json> {
    let provider = profile::resolve_account_provider(&super::accounts::find(service, account_id)?)
        .ok_or_else(|| {
            MailError::new(500, "account_provider_missing", "account has no provider")
        })?;
    let missing = missing_core_scopes(provider, &tokens.scopes);
    let capabilities = profile::capabilities_for(provider, &tokens.scopes);
    let status = if missing.is_empty() {
        "connected"
    } else {
        "permission_denied"
    };
    let error = if missing.is_empty() {
        Json::Null
    } else {
        Json::object(vec![
            ("code", Json::string("permission_denied")),
            (
                "message",
                Json::string(format!("missing required scope(s): {}", missing.join(", "))),
            ),
            ("retryable", Json::from(false)),
        ])
    };
    let saved = set_account_fields(service, account_id, |account| {
        if let Some(email) = email {
            set(account, "email", Json::string(email));
        }
        set(account, "scopes_granted", util::str_array(&tokens.scopes));
        set(account, "capabilities", capabilities.to_json());
        set(account, "status", Json::string(status));
        set(account, "last_error", error);
        set(
            account,
            "last_checked_at",
            Json::string(crate::time::now_rfc3339()),
        );
    })?;
    service.emit("mail.account.state", status_event(&saved));
    Ok(saved)
}

pub fn promote_default_if_none(service: &MailService, account_id: &str) {
    let _guard = service.lock_store();
    let Ok((mut accounts, default_id)) = super::accounts::load_doc(service) else {
        return;
    };
    if default_id.is_some() {
        return;
    }
    let Some(target) = store::find_item(&accounts, "id", account_id) else {
        return;
    };
    if target.get("status").and_then(Json::as_str) != Some("connected") {
        return;
    }
    for item in accounts.iter_mut() {
        set(item, "is_default", Json::from(false));
    }
    if let Some(item) = store::find_item_mut(&mut accounts, "id", account_id) {
        set(item, "is_default", Json::from(true));
    }
    let _ = super::accounts::save_doc(service, &accounts, Some(account_id));
}

pub fn record_provider_error(
    service: &MailService,
    account_id: &str,
    error: &MailError,
    mark_status: Option<&str>,
) {
    let message: String = service
        .scrub_text(&error.message)
        .chars()
        .take(400)
        .collect();
    let error_json = Json::object(vec![
        ("code", Json::string(&error.code)),
        ("message", Json::string(&message)),
        ("retryable", Json::from(error.retryable)),
    ]);
    let outcome = set_account_fields(service, account_id, |account| {
        set(account, "last_error", error_json);
        if let Some(status) = mark_status {
            set(account, "status", Json::string(status));
        }
        set(
            account,
            "last_checked_at",
            Json::string(crate::time::now_rfc3339()),
        );
    });
    if let Ok(saved) = outcome {
        service.emit("mail.account.state", status_event(&saved));
    }
}

pub fn mark_checked(service: &MailService, account_id: &str, status: &str) {
    if let Ok(saved) = set_account_fields(service, account_id, |account| {
        set(account, "status", Json::string(status));
        set(account, "last_error", Json::Null);
        set(
            account,
            "last_checked_at",
            Json::string(crate::time::now_rfc3339()),
        );
    }) {
        service.emit("mail.account.state", status_event(&saved));
    }
}

pub fn test(service: &MailService, account_id: &str) -> MailResult<Json> {
    let account = super::accounts::find(service, account_id)?;
    if account.get("status").and_then(Json::as_str) == Some("disconnected") {
        return Err(MailError::conflict(
            "account_disconnected",
            "reconnect this account before testing it",
        ));
    }
    let result = match super::providers::test_account(service, &account) {
        Ok(result) => result,
        Err(error) => {
            let status = match error.code.as_str() {
                "auth_expired" | "account_expired" => Some("expired"),
                "permission_denied" => Some("permission_denied"),
                "provider_unavailable" | "imap_unreachable" | "smtp_unreachable" => Some("offline"),
                "smtp_auth_failed" | "imap_auth_failed" => Some("failed"),
                _ => None,
            };
            record_provider_error(service, account_id, &error, status);
            return Err(error);
        }
    };
    let saved = set_account_fields(service, account_id, |item| {
        for key in [
            "email",
            "scopes_granted",
            "capabilities",
            "folders",
            "labels",
            "status",
            "last_error",
        ] {
            if let Some(value) = result.get(key) {
                set(item, key, value.clone());
            }
        }
        set(
            item,
            "last_checked_at",
            Json::string(crate::time::now_rfc3339()),
        );
    })?;
    service.emit("mail.account.state", status_event(&saved));
    Ok(view(&*service.credentials, &saved))
}

pub fn has_credential(service: &MailService, account: &Json) -> bool {
    credential_present(&*service.credentials, account)
}

/// Test-only helper retained for account routes that need a plain bool.
pub fn capabilities_true(capabilities: &Capabilities, key: &str) -> bool {
    match key {
        "read" => capabilities.read,
        "search" => capabilities.search,
        "draft" => capabilities.draft,
        "send" => capabilities.send,
        "archive" => capabilities.archive,
        "label" => capabilities.label,
        "folder" => capabilities.folder,
        "mark_read" => capabilities.mark_read,
        _ => false,
    }
}
