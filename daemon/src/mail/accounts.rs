//! Mail account records: non-secret metadata and keychain references only.

use crate::json::Json;

use super::credentials::{OAuthTokens, oauth_ref, password_ref, smtp_ref};
use super::service::MailService;
use super::store;
use super::types::{Capabilities, MailError, MailResult, ProviderKind};
use super::util;

pub use super::account_status::{
    has_credential, list_json, mark_checked, missing_core_scopes, promote_default_if_none,
    record_provider_error, set, set_account_fields, status_event, test, update_oauth_success,
    view as account_view,
};

pub fn find(service: &MailService, account_id: &str) -> MailResult<Json> {
    let (accounts, _) = load_doc(service)?;
    store::find_item(&accounts, "id", account_id)
        .cloned()
        .ok_or_else(|| {
            MailError::not_found(
                "account_not_found",
                format!("email account {account_id} does not exist"),
            )
        })
}

pub fn load_doc(service: &MailService) -> MailResult<(Vec<Json>, Option<String>)> {
    store::load_list(&service.app_data, "accounts.json")
}

pub fn save_doc(
    service: &MailService,
    accounts: &[Json],
    default_id: Option<&str>,
) -> MailResult<()> {
    store::save_list(
        &service.app_data,
        "accounts.json",
        "accounts",
        accounts,
        vec![(
            "default_account_id",
            Json::from(default_id.map(str::to_string)),
        )],
    )
}

pub fn mutate<F>(service: &MailService, change: F) -> MailResult<Json>
where
    F: FnOnce(&mut Vec<Json>, &mut Option<String>) -> MailResult<String>,
{
    let _guard = service.lock_store();
    let (mut accounts, mut default_id) = load_doc(service)?;
    let id = change(&mut accounts, &mut default_id)?;
    save_doc(service, &accounts, default_id.as_deref())?;
    accounts
        .into_iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some(id.as_str()))
        .ok_or_else(|| MailError::new(500, "account_missing", "account record vanished"))
}

pub fn create_record(service: &MailService, body: &Json) -> MailResult<Json> {
    util::reject_unknown(body, &["provider", "email", "display_name"], "account")?;
    let provider_name = util::required_text(body, "provider", "account")?;
    let provider = ProviderKind::parse(&provider_name).ok_or_else(|| {
        MailError::new(
            400,
            "invalid_provider",
            "provider must be gmail, microsoft365 or imap_smtp; IMAP/SMTP uses POST /v1/mail/accounts/imap",
        )
    })?;
    if provider == ProviderKind::ImapSmtp {
        return Err(MailError::new(
            400,
            "invalid_provider",
            "custom IMAP/SMTP accounts must pass validation through POST /v1/mail/accounts/imap",
        ));
    }
    let email = match util::optional_text(body, "email", "account")? {
        Some(value) => Some(util::normalize_email(&value)?),
        None => None,
    };
    let display_name = util::optional_text(body, "display_name", "account")?;
    let id = store::new_id("acct");
    let now = crate::time::now_rfc3339();
    let record = Json::object(vec![
        ("id", Json::string(&id)),
        ("provider", Json::string(provider.as_str())),
        ("email", Json::from(email)),
        ("display_name", Json::from(display_name)),
        ("auth_kind", Json::string("oauth")),
        ("status", Json::string("checking")),
        ("is_default", Json::from(false)),
        ("scopes_granted", Json::Array(Vec::new())),
        ("capabilities", Capabilities::none().to_json()),
        ("folders", Json::Array(Vec::new())),
        ("labels", Json::Array(Vec::new())),
        ("last_checked_at", Json::Null),
        ("last_error", Json::Null),
        ("credential_ref", Json::string(oauth_ref(&id))),
        ("created_at", Json::string(&now)),
        ("updated_at", Json::string(&now)),
    ]);
    let saved = mutate(service, |accounts, _default| {
        accounts.push(record.clone());
        Ok(id.clone())
    })?;
    service.emit(
        "mail.account.state",
        Json::object(vec![
            ("account_id", Json::string(&id)),
            ("status", Json::string("checking")),
        ]),
    );
    Ok(account_view(&*service.credentials, &saved))
}

pub fn insert_imap_record(
    service: &MailService,
    mut record: Json,
    default_if_first: bool,
) -> MailResult<Json> {
    let id = record
        .get("id")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let saved = mutate(service, |accounts, default_id| {
        if default_if_first && default_id.is_none() {
            *default_id = Some(id.clone());
            set(&mut record, "is_default", Json::from(true));
        }
        let default = record
            .get("is_default")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        accounts.push(record.clone());
        if default {
            for item in accounts.iter_mut() {
                if item.get("id").and_then(Json::as_str) != Some(id.as_str()) {
                    set(item, "is_default", Json::from(false));
                }
            }
        }
        Ok(id.clone())
    })?;
    service.emit("mail.account.state", status_event(&saved));
    Ok(account_view(&*service.credentials, &saved))
}

pub fn set_default(service: &MailService, account_id: &str) -> MailResult<Json> {
    let saved = mutate(service, |accounts, default_id| {
        let status = store::find_item(accounts, "id", account_id)
            .ok_or_else(|| {
                MailError::not_found(
                    "account_not_found",
                    format!("email account {account_id} does not exist"),
                )
            })?
            .get("status")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        if status == "disconnected" {
            return Err(MailError::conflict(
                "account_disconnected",
                "a disconnected account cannot be the default sender",
            ));
        }
        for item in accounts.iter_mut() {
            set(item, "is_default", Json::from(false));
        }
        if let Some(target) = store::find_item_mut(accounts, "id", account_id) {
            set(target, "is_default", Json::from(true));
        }
        *default_id = Some(account_id.to_string());
        Ok(account_id.to_string())
    })?;
    service.emit("mail.account.state", status_event(&saved));
    Ok(account_view(&*service.credentials, &saved))
}

/// Remove credentials and mark the account disconnected; the record, drafts,
/// summaries and receipts stay. Provider revocation is best effort.
pub fn disconnect(service: &MailService, account_id: &str) -> MailResult<Json> {
    let account = find(service, account_id)?;
    let provider = super::profile::resolve_account_provider(&account).ok_or_else(|| {
        MailError::new(500, "account_provider_missing", "account has no provider")
    })?;
    let revoke = if provider != ProviderKind::ImapSmtp {
        let tokens = super::credentials::load_tokens(&*service.credentials, account_id)
            .ok()
            .flatten();
        super::providers::revoke(service, &account, tokens.as_ref())
    } else {
        Json::object(vec![
            ("attempted", Json::from(false)),
            ("revoked", Json::from(false)),
            ("provider", Json::string("imap_smtp")),
        ])
    };
    let credentials_removed = if provider == ProviderKind::ImapSmtp {
        super::credentials::remove_password(&*service.credentials, account_id).unwrap_or(false)
    } else {
        super::credentials::remove_tokens(&*service.credentials, account_id).unwrap_or(false)
    };
    let saved = set_account_fields(service, account_id, |account| {
        set(account, "status", Json::string("disconnected"));
        set(account, "is_default", Json::from(false));
        set(account, "capabilities", Capabilities::none().to_json());
        set(account, "last_error", Json::Null);
    })?;
    let cancelled = super::send::cancel_account(service, account_id);
    clear_default_if(service, account_id);
    let view = account_view(&*service.credentials, &saved);
    service.emit("mail.account.state", status_event(&saved));
    Ok(Json::object(vec![
        ("account", view),
        ("disconnected", Json::from(true)),
        ("credentials_removed", Json::from(credentials_removed)),
        ("revoke", revoke),
        ("cancelled_sends", Json::from(cancelled as u64)),
    ]))
}

fn clear_default_if(service: &MailService, account_id: &str) {
    let _guard = service.lock_store();
    if let Ok((mut accounts, default_id)) = load_doc(service)
        && default_id.as_deref() == Some(account_id)
    {
        if let Some(item) = store::find_item_mut(&mut accounts, "id", account_id) {
            set(item, "is_default", Json::from(false));
        }
        let _ = save_doc(service, &accounts, None);
    }
}

pub fn default_account(service: &MailService) -> MailResult<Json> {
    let (accounts, default_id) = load_doc(service)?;
    let chosen = default_id
        .as_deref()
        .and_then(|id| store::find_item(&accounts, "id", id))
        .or_else(|| {
            accounts
                .iter()
                .find(|item| item.get("status").and_then(Json::as_str) == Some("connected"))
        })
        .cloned()
        .ok_or_else(|| {
            MailError::conflict(
                "no_default_account",
                "connect an email account before sending",
            )
        })?;
    Ok(chosen)
}

pub fn reference_for(provider: ProviderKind, id: &str) -> (String, Option<String>) {
    match provider {
        ProviderKind::ImapSmtp => (password_ref(id), Some(smtp_ref(id))),
        _ => (oauth_ref(id), None),
    }
}

/// Store updated account metadata after an OAuth token refresh succeeded.
pub fn tokens_snapshot(service: &MailService, id: &str) -> Option<OAuthTokens> {
    super::credentials::load_tokens(&*service.credentials, id)
        .ok()
        .flatten()
}
