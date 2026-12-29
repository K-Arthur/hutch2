//! Provider profiles: OAuth endpoints, least-privilege scopes and the
//! capability matrix each account's granted scopes or transport supports.

use crate::json::Json;
use crate::provider::credentials::CredentialStore;

use super::accounts;
use super::types::{Capabilities, ProviderKind};

pub const GMAIL_READONLY: &str = "https://www.googleapis.com/auth/gmail.readonly";
pub const GMAIL_COMPOSE: &str = "https://www.googleapis.com/auth/gmail.compose";
pub const GMAIL_MODIFY: &str = "https://www.googleapis.com/auth/gmail.modify";
pub const GOOGLE_USERINFO_EMAIL: &str = "https://www.googleapis.com/auth/userinfo.email";

pub const MS_OFFLINE: &str = "offline_access";
pub const MS_USER_READ: &str = "User.Read";
pub const MS_MAIL_READ: &str = "Mail.Read";
pub const MS_MAIL_SEND: &str = "Mail.Send";
pub const MS_MAIL_READ_WRITE: &str = "Mail.ReadWrite";

pub struct OAuthProfile {
    pub provider: ProviderKind,
    pub authorize_url: &'static str,
    pub token_url: &'static str,
    pub revoke_url: Option<&'static str>,
    pub base_scopes: &'static [&'static str],
    pub write_scope: &'static str,
    pub extra: &'static [(&'static str, &'static str)],
}

const GMAIL: OAuthProfile = OAuthProfile {
    provider: ProviderKind::Gmail,
    authorize_url: "https://accounts.google.com/o/oauth2/v2/auth",
    token_url: "https://oauth2.googleapis.com/token",
    revoke_url: Some("https://oauth2.googleapis.com/revoke"),
    base_scopes: &[GMAIL_READONLY, GMAIL_COMPOSE, GOOGLE_USERINFO_EMAIL],
    write_scope: GMAIL_MODIFY,
    extra: &[
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("include_granted_scopes", "true"),
    ],
};

const MICROSOFT: OAuthProfile = OAuthProfile {
    provider: ProviderKind::Microsoft365,
    authorize_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
    token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
    revoke_url: None,
    base_scopes: &[MS_OFFLINE, MS_USER_READ, MS_MAIL_READ, MS_MAIL_SEND],
    write_scope: MS_MAIL_READ_WRITE,
    extra: &[("response_mode", "query")],
};

pub fn oauth_profile(provider: ProviderKind) -> Option<&'static OAuthProfile> {
    match provider {
        ProviderKind::Gmail => Some(&GMAIL),
        ProviderKind::Microsoft365 => Some(&MICROSOFT),
        ProviderKind::ImapSmtp => None,
    }
}

/// Scopes requested for a sign-in. The write scope is only added when the
/// caller asks for mailbox actions (archive, labels, mark read, move).
pub fn requested_scopes(provider: ProviderKind, include_write: bool) -> Vec<String> {
    let Some(profile) = oauth_profile(provider) else {
        return Vec::new();
    };
    let mut scopes: Vec<String> = profile
        .base_scopes
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    if include_write {
        scopes.push(profile.write_scope.to_string());
    }
    scopes
}

pub fn split_scopes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split([' ', ',']) {
        let value = part.trim();
        if !value.is_empty() && !out.iter().any(|item| item == value) {
            out.push(value.to_string());
        }
    }
    out
}

fn has(scopes: &[String], suffix: &str) -> bool {
    scopes
        .iter()
        .any(|scope| scope.eq_ignore_ascii_case(suffix) || scope.ends_with(&format!("/{suffix}")))
}

/// Gmail scopes are full URLs; Microsoft scopes are short names or Graph URLs.
pub fn gmail_capabilities(scopes: &[String]) -> Capabilities {
    let full = has(scopes, "https://mail.google.com/")
        || scopes
            .iter()
            .any(|scope| scope == "https://mail.google.com/")
        || has(scopes, "gmail.modify");
    let readonly = has(scopes, "gmail.readonly") || full;
    let compose = has(scopes, "gmail.compose") || full;
    let modify = has(scopes, "gmail.modify") || full;
    Capabilities {
        read: readonly || modify,
        search: readonly || modify,
        draft: compose || modify,
        send: compose || modify,
        archive: modify,
        label: modify,
        folder: readonly || modify,
        mark_read: modify,
        undelete: false,
    }
}

pub fn microsoft_capabilities(scopes: &[String]) -> Capabilities {
    let read = has(scopes, "Mail.Read") || has(scopes, "Mail.ReadWrite");
    let write = has(scopes, "Mail.ReadWrite");
    let send = has(scopes, "Mail.Send");
    Capabilities {
        read,
        search: read,
        draft: read || send,
        send,
        archive: write,
        label: write,
        folder: read,
        mark_read: write,
        undelete: false,
    }
}

pub fn capabilities_for(provider: ProviderKind, scopes: &[String]) -> Capabilities {
    match provider {
        ProviderKind::Gmail => gmail_capabilities(scopes),
        ProviderKind::Microsoft365 => microsoft_capabilities(scopes),
        ProviderKind::ImapSmtp => Capabilities::none(),
    }
}

/// Capabilities an IMAP/SMTP account gets after its saved folders are known.
pub fn imap_capabilities(folders: &[super::types::Folder], has_smtp: bool) -> Capabilities {
    let has_archive = folders.iter().any(|folder| {
        folder
            .role
            .as_deref()
            .is_some_and(|role| role.eq_ignore_ascii_case("archive"))
            || folder.name.eq_ignore_ascii_case("archive")
    });
    Capabilities {
        read: true,
        search: true,
        draft: true,
        send: has_smtp,
        archive: has_archive,
        label: false,
        folder: true,
        mark_read: true,
        undelete: false,
    }
}

/// Provider catalog for `GET /v1/mail/providers` (no secrets).
pub fn catalog(credentials: &dyn CredentialStore) -> Json {
    let mut providers = Vec::new();
    for provider in [
        ProviderKind::Gmail,
        ProviderKind::Microsoft365,
        ProviderKind::ImapSmtp,
    ] {
        let entry = match oauth_profile(provider) {
            Some(profile) => oauth_provider_json(credentials, provider, profile),
            None => imap_provider_json(),
        };
        providers.push(entry);
    }
    Json::object(vec![
        ("providers", Json::Array(providers)),
        (
            "defaults",
            Json::object(vec![
                ("search_limit", Json::from(25u32)),
                ("oauth_timeout_seconds", Json::from(600u32)),
                (
                    "max_attachments",
                    Json::from(super::util::MAX_ATTACHMENTS as u32),
                ),
            ]),
        ),
    ])
}

fn oauth_provider_json(
    credentials: &dyn CredentialStore,
    provider: ProviderKind,
    profile: &OAuthProfile,
) -> Json {
    let app = super::apps::view(credentials, provider);
    let mut all = requested_scopes(provider, false);
    let optional = vec![profile.write_scope.to_string()];
    all.extend(optional.iter().cloned());
    let potential = capabilities_for(provider, &all);
    Json::object(vec![
        ("id", Json::string(provider.as_str())),
        ("label", Json::string(provider.label())),
        ("auth_kind", Json::string("oauth")),
        ("authorize_url", Json::string(profile.authorize_url)),
        ("token_url", Json::string(profile.token_url)),
        (
            "revoke_url",
            Json::from(profile.revoke_url.map(Json::string)),
        ),
        (
            "scopes",
            super::util::str_array(&requested_scopes(provider, false)),
        ),
        ("optional_scopes", super::util::str_array(&optional)),
        ("callback", Json::string("http://127.0.0.1:<port>/callback")),
        ("pkce", Json::string("S256")),
        (
            "token_storage",
            Json::string("OS keychain (reference only in config)"),
        ),
        ("capabilities", potential.to_json()),
        (
            "configured",
            Json::from(
                app.get("configured")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
            ),
        ),
        ("app", app),
    ])
}

fn imap_provider_json() -> Json {
    Json::object(vec![
        ("id", Json::string("imap_smtp")),
        ("label", Json::string("Custom IMAP and SMTP")),
        ("auth_kind", Json::string("password")),
        (
            "fields",
            Json::object(vec![
                ("email", Json::string("Required")),
                ("imap_host", Json::string("Required")),
                ("imap_port", Json::string("Default 993")),
                ("imap_tls", Json::string("Required unless local opt-in")),
                ("smtp_host", Json::string("Required")),
                ("smtp_port", Json::string("Default 465")),
                ("smtp_tls", Json::string("Required unless local opt-in")),
                ("username", Json::string("Defaults to email")),
            ]),
        ),
        ("capabilities", Capabilities::all().to_json()),
        ("tls_required_by_default", Json::from(true)),
        (
            "token_storage",
            Json::string("OS keychain (reference only in config)"),
        ),
        ("configured", Json::from(true)),
    ])
}

/// Labels or folders returned alongside capabilities; safe account metadata.
pub fn account_provider_view(account: &Json) -> Json {
    let provider = account
        .get("provider")
        .and_then(Json::as_str)
        .and_then(ProviderKind::parse)
        .unwrap_or(ProviderKind::ImapSmtp);
    Json::object(vec![
        ("provider", Json::string(provider.as_str())),
        ("label", Json::string(provider.label())),
        ("auth_kind", Json::string(provider.auth_kind())),
    ])
}

pub fn resolve_account_provider(account: &Json) -> Option<ProviderKind> {
    account
        .get("provider")
        .and_then(Json::as_str)
        .and_then(ProviderKind::parse)
}

pub fn default_capabilities(provider: ProviderKind) -> Capabilities {
    match provider {
        ProviderKind::Gmail => gmail_capabilities(&requested_scopes(provider, true)),
        ProviderKind::Microsoft365 => microsoft_capabilities(&requested_scopes(provider, true)),
        ProviderKind::ImapSmtp => Capabilities::none(),
    }
}

pub fn account_view(credentials: &dyn CredentialStore, account: &Json) -> Json {
    let _ = credentials;
    let provider = resolve_account_provider(account).unwrap_or(ProviderKind::ImapSmtp);
    let mut view = account.clone();
    if let Json::Object(entries) = &mut view {
        entries.push(("provider_label".to_string(), Json::string(provider.label())));
        entries.push(("auth_kind".to_string(), Json::string(provider.auth_kind())));
        entries.push((
            "credential_present".to_string(),
            Json::from(super::credentials::credential_present(credentials, account)),
        ));
    }
    view
}

/// True when the provider supports fetching folders for the account.
pub fn account_id_of(account: &Json) -> &str {
    account.get("id").and_then(Json::as_str).unwrap_or("")
}

pub fn status_view(account: &Json) -> Json {
    Json::object(vec![
        ("account_id", Json::string(account_id_of(account))),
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
            "last_checked_at",
            account
                .get("last_checked_at")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        (
            "last_error",
            account.get("last_error").cloned().unwrap_or(Json::Null),
        ),
    ])
}

/// List accounts for the summary side of the route.
pub fn accounts_list_json(service: &super::service::MailService) -> super::types::MailResult<Json> {
    accounts::list_json(service)
}
