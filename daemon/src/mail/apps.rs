//! Bring-your-own OAuth client credentials for Gmail and Microsoft 365. A
//! saved app lives only in the OS keychain; environment variables provide the
//! process-level alternative. Responses show a masked client id only.

use crate::json::{self, Json};
use crate::provider::credentials::CredentialStore;

use super::types::{MailError, MailResult, ProviderKind};

#[derive(Clone, Debug)]
pub struct AppCredentials {
    pub client_id: String,
    pub client_secret: Option<String>,
}

pub fn app_reference(provider: ProviderKind) -> String {
    let env_name = match provider {
        ProviderKind::Gmail => "google",
        ProviderKind::Microsoft365 => "microsoft",
        ProviderKind::ImapSmtp => "imap",
    };
    format!("keychain:hutch/mail/_app-{env_name}/app")
}

fn env_names(provider: ProviderKind) -> (&'static str, &'static str) {
    match provider {
        ProviderKind::Gmail => (
            "HUTCH_MAIL_GOOGLE_CLIENT_ID",
            "HUTCH_MAIL_GOOGLE_CLIENT_SECRET",
        ),
        ProviderKind::Microsoft365 => (
            "HUTCH_MAIL_MICROSOFT_CLIENT_ID",
            "HUTCH_MAIL_MICROSOFT_CLIENT_SECRET",
        ),
        ProviderKind::ImapSmtp => ("", ""),
    }
}

/// Resolve the OAuth client for a provider. Environment first, then keychain.
pub fn resolve_app(
    credentials: &dyn CredentialStore,
    provider: ProviderKind,
) -> MailResult<Option<AppCredentials>> {
    if provider == ProviderKind::ImapSmtp {
        return Ok(None);
    }
    let (id_name, secret_name) = env_names(provider);
    let env_id = std::env::var(id_name)
        .ok()
        .filter(|value| !value.trim().is_empty());
    let env_secret = std::env::var(secret_name)
        .ok()
        .filter(|value| !value.trim().is_empty());
    if let Some(client_id) = env_id {
        return Ok(Some(AppCredentials {
            client_id: client_id.trim().to_string(),
            client_secret: env_secret,
        }));
    }
    let reference = app_reference(provider);
    let present = credentials
        .mail_credential_present(&reference)
        .map_err(|error| MailError::new(502, "credential_store_failed", error))?;
    if !present {
        return Ok(None);
    }
    let raw = credentials
        .mail_credential_resolve(&reference)
        .map_err(|error| MailError::new(502, "credential_store_failed", error))?;
    let doc = json::parse(&raw)
        .map_err(|_| MailError::new(502, "oauth_app_corrupt", "the saved OAuth app is not JSON"))?;
    let client_id = doc
        .get("client_id")
        .and_then(Json::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if client_id.is_empty() {
        return Err(MailError::new(
            502,
            "oauth_app_corrupt",
            "the saved OAuth app has no client id",
        ));
    }
    let client_secret = doc
        .get("client_secret")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    Ok(Some(AppCredentials {
        client_id,
        client_secret,
    }))
}

pub fn configured(credentials: &dyn CredentialStore, provider: ProviderKind) -> bool {
    resolve_app(credentials, provider).ok().flatten().is_some()
}

fn mask(value: &str) -> String {
    if value.len() <= 8 {
        return "••••".to_string();
    }
    format!("{}…{}", &value[..4], &value[value.len() - 4..])
}

/// Masked app view: client id is masked and the secret is never returned.
pub fn view(credentials: &dyn CredentialStore, provider: ProviderKind) -> Json {
    let app = resolve_app(credentials, provider).ok().flatten();
    let env_name = env_names(provider).0;
    let source = match &app {
        None => Json::Null,
        Some(_) if env_name.is_empty() => Json::Null,
        Some(_) if std::env::var(env_name).is_ok_and(|value| !value.trim().is_empty()) => {
            Json::string("environment")
        }
        Some(_) => Json::string("keychain"),
    };
    Json::object(vec![
        ("provider", Json::string(provider.as_str())),
        ("configured", Json::from(app.is_some())),
        (
            "client_id_masked",
            app.as_ref()
                .map_or(Json::Null, |item| Json::string(mask(&item.client_id))),
        ),
        (
            "client_secret_present",
            Json::from(
                app.as_ref()
                    .is_some_and(|item| item.client_secret.is_some()),
            ),
        ),
        ("source", source),
        ("reference", Json::string(app_reference(provider))),
    ])
}

pub fn put(
    credentials: &dyn CredentialStore,
    provider: ProviderKind,
    body: &Json,
) -> MailResult<Json> {
    if provider == ProviderKind::ImapSmtp {
        return Err(MailError::new(
            400,
            "invalid_provider",
            "IMAP/SMTP accounts use passwords, not an OAuth app",
        ));
    }
    super::util::reject_unknown(body, &["client_id", "client_secret"], "OAuth app")?;
    let client_id = super::util::required_text(body, "client_id", "OAuth app")?;
    if !(6..=256).contains(&client_id.len()) || !client_id.chars().all(|ch| ch.is_ascii_graphic()) {
        return Err(MailError::new(
            400,
            "invalid_oauth_app",
            "client_id must be 6-256 visible characters",
        ));
    }
    let client_secret = super::util::optional_text(body, "client_secret", "OAuth app")?;
    if let Some(secret) = &client_secret
        && (secret.len() > 512 || !secret.chars().all(|ch| ch.is_ascii_graphic()))
    {
        return Err(MailError::new(
            400,
            "invalid_oauth_app",
            "client_secret must be visible characters",
        ));
    }
    let record = Json::object(vec![
        ("client_id", Json::string(client_id)),
        ("client_secret", Json::from(client_secret)),
    ]);
    let reference = app_reference(provider);
    credentials
        .mail_credential_store(&reference, &record.to_string())
        .map_err(|error| MailError::new(502, "credential_store_failed", error))?;
    crate::provider::config_cache::invalidate_config();
    Ok(view(credentials, provider))
}

pub fn remove(credentials: &dyn CredentialStore, provider: ProviderKind) -> MailResult<Json> {
    if provider == ProviderKind::ImapSmtp {
        return Err(MailError::new(
            404,
            "oauth_app_not_found",
            "IMAP/SMTP accounts do not use an OAuth app",
        ));
    }
    let reference = app_reference(provider);
    let removed = credentials
        .mail_credential_remove(&reference)
        .map_err(|error| MailError::new(502, "credential_store_failed", error))?;
    crate::provider::config_cache::invalidate_config();
    if !removed && !configured(credentials, provider) {
        return Err(MailError::new(
            404,
            "oauth_app_not_found",
            format!("no OAuth app is saved for {}", provider.label()),
        ));
    }
    Ok(view(credentials, provider))
}
