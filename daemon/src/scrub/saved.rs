//! Saved secret values for the post-execution scrub.
//!
//! References come from the daemon's own configuration records and are read
//! only through the allowlisted `CredentialStore` operations. A configured
//! reference that is present must resolve; any failure means the scrub check
//! cannot run and the caller withholds the result. Values are never logged,
//! recorded or placed in error messages.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::json::{self, Json};
use crate::provider::credentials::CredentialStore;
use crate::provider::types::AuthMethod;

use super::{SecretScrub, WITHHELD, withheld_json};

/// The source of saved secret values: configured references resolved through
/// the daemon's allowlisted `CredentialStore`.
pub struct SecretScrubber {
    app_data: PathBuf,
    credentials: Arc<dyn CredentialStore>,
    cache: super::cache::ScrubCache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SecretKind {
    Provider,
    Plan,
    ChatGpt,
    Channel,
    Fcm,
    Platform,
    VideoGen,
    Mail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SecretRef {
    kind: SecretKind,
    reference: String,
}

impl SecretScrubber {
    pub fn new(app_data: impl Into<PathBuf>, credentials: Arc<dyn CredentialStore>) -> Self {
        Self {
            app_data: app_data.into(),
            credentials,
            cache: super::cache::ScrubCache::new(),
        }
    }

    /// Resolve every configured saved secret, reusing the values while the
    /// configuration stamp is unchanged. Any failure means the check did not
    /// run and the caller must withhold the result.
    pub fn collect(&self) -> Result<SecretScrub, String> {
        self.cache
            .collect(&self.app_data, || self.collect_configured())
    }

    fn collect_configured(&self) -> Result<SecretScrub, String> {
        let refs = configured_refs(&self.app_data)?;
        let mut values = Vec::new();
        for item in refs {
            self.resolve_ref(&item, &mut values)?;
        }
        for name in [
            "HUTCH_MAIL_GOOGLE_CLIENT_SECRET",
            "HUTCH_MAIL_MICROSOFT_CLIENT_SECRET",
        ] {
            if let Ok(value) = std::env::var(name)
                && !value.trim().is_empty()
            {
                values.push(value);
            }
        }
        Ok(SecretScrub::new(values))
    }

    /// Scrub one text value, replacing it with the placeholder when the check
    /// cannot run.
    pub fn scrub_text(&self, text: &str) -> String {
        match self.collect() {
            Ok(scrub) => scrub.scrub(text),
            Err(_) => WITHHELD.to_string(),
        }
    }

    /// Scrub string leaves of a structured value; when the check cannot run,
    /// every non-control string leaf is replaced with the placeholder so the
    /// message still routes without carrying content.
    pub fn scrub_json(&self, value: &Json) -> Json {
        match self.collect() {
            Ok(scrub) => scrub.scrub_json(value),
            Err(_) => withheld_json(value),
        }
    }

    /// Scrub an ACP line when it can carry a tool result or error, leaving
    /// streaming model text alone in the common case.
    pub fn scrub_message(&self, value: &Json) -> Json {
        if crate::scrub::message_needs_scrub(value) {
            self.scrub_json(value)
        } else {
            value.clone()
        }
    }

    fn resolve_ref(&self, item: &SecretRef, values: &mut Vec<String>) -> Result<(), String> {
        match item.kind {
            SecretKind::Provider => {
                if self.credentials.provider_key_present(&item.reference)? {
                    let secret = self.credentials.provider_key_resolve(&item.reference)?;
                    values.push(secret);
                }
            }
            SecretKind::Plan => values.push(self.credentials.plan_key_resolve(&item.reference)?),
            SecretKind::Channel => {
                values.push(
                    self.credentials
                        .channel_credential_resolve(&item.reference)?,
                );
            }
            SecretKind::ChatGpt => {
                let raw = self.credentials.chatgpt_tokens_resolve(&item.reference)?;
                collect_json_secret_values(&raw, values)?;
            }
            SecretKind::Fcm => {
                let raw = self.credentials.fcm_credential_resolve(&item.reference)?;
                collect_json_secret_values(&raw, values)?;
            }
            SecretKind::Platform => {
                let raw = self.credentials.platform_tokens_resolve(&item.reference)?;
                collect_json_secret_values(&raw, values)?;
            }
            SecretKind::VideoGen => {
                if self.credentials.videogen_key_present(&item.reference)? {
                    let secret = self.credentials.videogen_key_resolve(&item.reference)?;
                    values.push(secret);
                }
            }
            SecretKind::Mail => {
                if self.credentials.mail_credential_present(&item.reference)? {
                    let raw = self.credentials.mail_credential_resolve(&item.reference)?;
                    if collect_json_secret_values(&raw, values).is_err() {
                        values.push(raw);
                    }
                }
            }
        }
        Ok(())
    }
}

fn configured_refs(app_data: &Path) -> Result<Vec<SecretRef>, String> {
    let mut refs = Vec::new();
    for record in crate::provider::load_providers(app_data)?.values() {
        if record.provider.auth.method != AuthMethod::None {
            push_ref(
                &mut refs,
                SecretKind::Provider,
                &record.provider.auth.credential_ref,
            );
        }
        for key in &record.bot_keys {
            push_ref(&mut refs, SecretKind::Provider, &key.key_ref);
        }
    }
    collect_channel_refs(app_data, &mut refs)?;
    collect_subscription_refs(app_data, &mut refs)?;
    collect_platform_refs(app_data, &mut refs)?;
    collect_videogen_refs(app_data, &mut refs)?;
    collect_mail_refs(app_data, &mut refs)?;
    let devices = app_data.join("push").join("devices.json");
    if devices.exists() && has_devices(&devices)? {
        push_ref(
            &mut refs,
            SecretKind::Fcm,
            &crate::push::default_credential_reference(),
        );
    }
    Ok(refs)
}

fn collect_channel_refs(app_data: &Path, refs: &mut Vec<SecretRef>) -> Result<(), String> {
    let channels_path = crate::channels::config::config_path(app_data);
    if !channels_path.exists() {
        return Ok(());
    }
    let channels = crate::channels::config::load_config(app_data)?;
    if let Some(telegram) = channels.telegram {
        push_ref(refs, SecretKind::Channel, &telegram.credential_ref);
    }
    if let Some(email) = channels.email {
        push_ref(refs, SecretKind::Channel, &email.password_ref);
        if let Some(reference) = email.smtp_password_ref {
            push_ref(refs, SecretKind::Channel, &reference);
        }
    }
    Ok(())
}

fn collect_platform_refs(app_data: &Path, refs: &mut Vec<SecretRef>) -> Result<(), String> {
    let path = app_data.join("studio").join("accounts.json");
    let Some(value) = read_json_if_exists(&path)? else {
        return Ok(());
    };
    for account in value
        .get("accounts")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(reference) = account.get("token_ref").and_then(Json::as_str) {
            push_ref(refs, SecretKind::Platform, reference);
        }
    }
    Ok(())
}

fn collect_videogen_refs(app_data: &Path, refs: &mut Vec<SecretRef>) -> Result<(), String> {
    let path = app_data
        .join("studio")
        .join("videogen")
        .join("providers.json");
    let Some(value) = read_json_if_exists(&path)? else {
        return Ok(());
    };
    if let Some(entries) = value.get("providers").and_then(Json::as_object) {
        for (_adapter, config) in entries {
            if let Some(reference) = config.get("credential_ref").and_then(Json::as_str)
                && !reference.is_empty()
            {
                push_ref(refs, SecretKind::VideoGen, reference);
            }
        }
    }
    Ok(())
}

fn collect_mail_refs(app_data: &Path, refs: &mut Vec<SecretRef>) -> Result<(), String> {
    let path = app_data.join("mail").join("accounts.json");
    if let Some(value) = read_json_if_exists(&path)? {
        for account in value
            .get("accounts")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            for key in ["credential_ref", "smtp_credential_ref"] {
                if let Some(reference) = account.get(key).and_then(Json::as_str)
                    && !reference.is_empty()
                {
                    push_ref(refs, SecretKind::Mail, reference);
                }
            }
        }
    }
    for provider in ["google", "microsoft"] {
        push_ref(
            refs,
            SecretKind::Mail,
            &format!("keychain:hutch/mail/_app-{provider}/app"),
        );
    }
    Ok(())
}

fn collect_subscription_refs(app_data: &Path, refs: &mut Vec<SecretRef>) -> Result<(), String> {
    let directory = app_data.join("subscriptions");
    for id in ["opencode-go", "commandcode"] {
        let path = directory.join(format!("{id}.json"));
        let Some(value) = read_json_if_exists(&path)? else {
            continue;
        };
        if let Some(reference) = value.get("key_ref").and_then(Json::as_str) {
            push_ref(refs, SecretKind::Plan, reference);
        }
    }
    let chatgpt = directory.join("chatgpt.json");
    if let Some(value) = read_json_if_exists(&chatgpt)? {
        let signed_out = value
            .get("signed_out_at")
            .is_some_and(|value| !matches!(value, Json::Null));
        if !signed_out {
            push_ref(
                refs,
                SecretKind::ChatGpt,
                &crate::subscription::config::credential_ref(),
            );
        }
    }
    Ok(())
}

fn read_json_if_exists(path: &Path) -> Result<Option<Json>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => json::parse(&text)
            .map(Some)
            .map_err(|error| format!("cannot parse {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

fn has_devices(path: &Path) -> Result<bool, String> {
    let Some(value) = read_json_if_exists(path)? else {
        return Ok(false);
    };
    Ok(value
        .get("devices")
        .and_then(Json::as_array)
        .is_some_and(|items| !items.is_empty()))
}

fn push_ref(refs: &mut Vec<SecretRef>, kind: SecretKind, reference: &str) {
    let item = SecretRef {
        kind,
        reference: reference.to_string(),
    };
    if !refs.contains(&item) {
        refs.push(item);
    }
}

/// A resolved JSON secret (ChatGPT token set, FCM service account) contributes
/// every value of a secret-named field plus the raw string itself.
fn collect_json_secret_values(raw: &str, values: &mut Vec<String>) -> Result<(), String> {
    let Ok(value) = json::parse(raw) else {
        return Err("a saved JSON credential could not be parsed".to_string());
    };
    let mut seen = BTreeSet::new();
    collect_secret_fields(&value, None, &mut seen);
    values.push(raw.to_string());
    values.extend(seen);
    Ok(())
}

fn collect_secret_fields(value: &Json, key: Option<&str>, found: &mut BTreeSet<String>) {
    if let Some(key) = key
        && is_secret_field(key)
        && let Some(text) = value.as_str()
        && !text.is_empty()
    {
        found.insert(text.to_string());
    }
    match value {
        Json::Object(entries) => {
            for (name, child) in entries {
                collect_secret_fields(child, Some(name), found);
            }
        }
        Json::Array(items) => {
            for child in items {
                collect_secret_fields(child, key, found);
            }
        }
        _ => {}
    }
}

fn is_secret_field(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower == "private_key"
}
