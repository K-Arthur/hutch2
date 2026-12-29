//! Per-account secrets in the OS keychain: OAuth token bundles and IMAP/SMTP
//! passwords. Only references live in account files and API responses.

use crate::json::{self, Json};
use crate::provider::credentials::CredentialStore;

use super::types::{MailError, MailResult};

#[derive(Clone, Debug)]
pub struct OAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: String,
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MailPassword {
    pub password: String,
    pub smtp_password: Option<String>,
}

pub fn oauth_ref(account_id: &str) -> String {
    format!("keychain:hutch/mail/{account_id}/oauth")
}

pub fn password_ref(account_id: &str) -> String {
    format!("keychain:hutch/mail/{account_id}/password")
}

pub fn smtp_ref(account_id: &str) -> String {
    format!("keychain:hutch/mail/{account_id}/smtp")
}

impl OAuthTokens {
    pub fn parse(raw: &str) -> MailResult<Self> {
        let doc = json::parse(raw).map_err(|_| {
            MailError::new(502, "credential_corrupt", "stored mail token is not JSON")
        })?;
        let access_token = doc
            .get("access_token")
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                MailError::new(
                    502,
                    "credential_corrupt",
                    "stored mail token has no access token",
                )
            })?
            .to_string();
        let refresh_token = doc
            .get("refresh_token")
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let expires_at = doc
            .get("expires_at")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let scopes = doc
            .get("scopes")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            access_token,
            refresh_token,
            expires_at,
            scopes,
        })
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("access_token", Json::string(&self.access_token)),
            ("refresh_token", Json::from(self.refresh_token.clone())),
            ("expires_at", Json::string(&self.expires_at)),
            ("scopes", super::util::str_array(&self.scopes)),
        ])
    }
}

pub fn store_tokens(
    credentials: &dyn CredentialStore,
    account_id: &str,
    tokens: &OAuthTokens,
) -> MailResult<()> {
    credentials
        .mail_credential_store(&oauth_ref(account_id), &tokens.to_json().to_string())
        .map_err(store_failed)?;
    crate::provider::config_cache::invalidate_config();
    Ok(())
}

pub fn load_tokens(
    credentials: &dyn CredentialStore,
    account_id: &str,
) -> MailResult<Option<OAuthTokens>> {
    let reference = oauth_ref(account_id);
    let present = credentials
        .mail_credential_present(&reference)
        .map_err(store_failed)?;
    if !present {
        return Ok(None);
    }
    let raw = credentials
        .mail_credential_resolve(&reference)
        .map_err(store_failed)?;
    OAuthTokens::parse(&raw).map(Some)
}

pub fn remove_tokens(credentials: &dyn CredentialStore, account_id: &str) -> MailResult<bool> {
    let removed = credentials
        .mail_credential_remove(&oauth_ref(account_id))
        .map_err(store_failed)?;
    crate::provider::config_cache::invalidate_config();
    Ok(removed)
}

pub fn store_password(
    credentials: &dyn CredentialStore,
    account_id: &str,
    value: &MailPassword,
) -> MailResult<()> {
    credentials
        .mail_credential_store(&password_ref(account_id), &value.password)
        .map_err(store_failed)?;
    crate::provider::config_cache::invalidate_config();
    match &value.smtp_password {
        Some(secret) if secret != &value.password => credentials
            .mail_credential_store(&smtp_ref(account_id), secret)
            .map_err(store_failed)?,
        _ => {
            let _ = credentials.mail_credential_remove(&smtp_ref(account_id));
        }
    }
    crate::provider::config_cache::invalidate_config();
    Ok(())
}

pub fn load_password(
    credentials: &dyn CredentialStore,
    account_id: &str,
) -> MailResult<MailPassword> {
    let present = credentials
        .mail_credential_present(&password_ref(account_id))
        .map_err(store_failed)?;
    if !present {
        return Err(MailError::new(
            409,
            "credential_missing",
            "the mailbox password is not in the OS keychain",
        ));
    }
    let password = credentials
        .mail_credential_resolve(&password_ref(account_id))
        .map_err(store_failed)?;
    let smtp_present = credentials
        .mail_credential_present(&smtp_ref(account_id))
        .map_err(store_failed)?;
    let smtp_password = if smtp_present {
        Some(
            credentials
                .mail_credential_resolve(&smtp_ref(account_id))
                .map_err(store_failed)?,
        )
    } else {
        None
    };
    Ok(MailPassword {
        password,
        smtp_password,
    })
}

pub fn remove_password(credentials: &dyn CredentialStore, account_id: &str) -> MailResult<bool> {
    let password = credentials
        .mail_credential_remove(&password_ref(account_id))
        .map_err(store_failed)?;
    let smtp = credentials
        .mail_credential_remove(&smtp_ref(account_id))
        .map_err(store_failed)?;
    crate::provider::config_cache::invalidate_config();
    Ok(password || smtp)
}

pub fn credential_present(credentials: &dyn CredentialStore, account: &Json) -> bool {
    let Some(reference) = account.get("credential_ref").and_then(Json::as_str) else {
        return false;
    };
    if !reference.starts_with("keychain:hutch/mail/") {
        return false;
    }
    credentials
        .mail_credential_present(reference)
        .unwrap_or(false)
}

fn store_failed(error: String) -> MailError {
    MailError::new(502, "credential_store_failed", error)
}
