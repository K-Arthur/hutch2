//! Typed, validated secret references.
//!
//! Supported sources: `vault:user/<id>`, `vault:bot/<bot>/<id>`, `env:<NAME>`,
//! `keychain:<service>/<provider>[/<slot>]`, `file:<absolute path>`.
//! `external:<provider>/<id>` parses only to fail closed at resolution because
//! no external provider is configured; `command:` is refused outright. An
//! unresolved reference is never treated as empty.

use std::path::{Component, PathBuf};

use super::error::VaultError;
use super::record::{Owner, validate_bot_id, validate_id};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretRef {
    Vault {
        owner: Owner,
        id: String,
    },
    Env {
        name: String,
    },
    Keychain {
        service: String,
        provider: String,
        slot: Option<String>,
    },
    File {
        path: PathBuf,
    },
    External {
        provider: String,
        id: String,
    },
}

impl SecretRef {
    pub fn parse(raw: &str) -> Result<Self, VaultError> {
        let text = raw.trim();
        if text.is_empty() || text.len() > 4096 || text.chars().any(char::is_control) {
            return Err(VaultError::InvalidReference(
                "the secret reference is empty or malformed".to_string(),
            ));
        }
        if let Some(name) = text.strip_prefix("env:") {
            validate_env_name(name)?;
            return Ok(Self::Env {
                name: name.to_string(),
            });
        }
        if let Some(rest) = text.strip_prefix("keychain:") {
            return parse_keychain(rest);
        }
        if let Some(rest) = text.strip_prefix("vault:") {
            return parse_vault(rest);
        }
        if let Some(rest) = text.strip_prefix("file:") {
            return parse_file(rest);
        }
        if let Some(rest) = text.strip_prefix("external:") {
            return parse_external(rest);
        }
        if text.starts_with("command:") {
            return Err(VaultError::UnsupportedReference(
                "command-backed secret references are not supported".to_string(),
            ));
        }
        Err(VaultError::InvalidReference(
            "the secret reference must start with vault:, env:, keychain:, file: or external:"
                .to_string(),
        ))
    }

    pub fn canonical(&self) -> String {
        match self {
            Self::Vault { owner, id } => vault_reference(owner, id),
            Self::Env { name } => format!("env:{name}"),
            Self::Keychain {
                service,
                provider,
                slot,
            } => match slot {
                Some(slot) => format!("keychain:{service}/{provider}/{slot}"),
                None => format!("keychain:{service}/{provider}"),
            },
            Self::File { path } => format!("file:{}", path.display()),
            Self::External { provider, id } => format!("external:{provider}/{id}"),
        }
    }

    pub fn is_vault(&self) -> bool {
        matches!(self, Self::Vault { .. })
    }
}

pub fn vault_reference(owner: &Owner, id: &str) -> String {
    match owner {
        Owner::User => format!("vault:user/{id}"),
        Owner::Bot(bot) => format!("vault:bot/{bot}/{id}"),
    }
}

pub fn parse_vault_reference(reference: &str) -> Result<(Owner, String), VaultError> {
    match SecretRef::parse(reference)? {
        SecretRef::Vault { owner, id } => Ok((owner, id)),
        _ => Err(VaultError::InvalidReference(
            "the reference is not a vault reference".to_string(),
        )),
    }
}

pub fn validate_env_name(name: &str) -> Result<(), VaultError> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(VaultError::InvalidReference(
            "the environment reference has no variable name".to_string(),
        ));
    };
    if !(first.is_ascii_alphabetic() || first == '_')
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        || name.len() > 256
    {
        return Err(VaultError::InvalidReference(
            "the environment variable name is malformed".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_segment(kind: &str, value: &str) -> Result<(), VaultError> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(VaultError::InvalidReference(format!(
            "the {kind} segment is malformed"
        )));
    }
    Ok(())
}

fn parse_vault(rest: &str) -> Result<SecretRef, VaultError> {
    if let Some(id) = rest.strip_prefix("user/") {
        validate_id(id)?;
        return Ok(SecretRef::Vault {
            owner: Owner::User,
            id: id.to_string(),
        });
    }
    if let Some(rest) = rest.strip_prefix("bot/") {
        let mut parts = rest.splitn(2, '/');
        let bot = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        validate_bot_id(bot)?;
        validate_id(id)?;
        return Ok(SecretRef::Vault {
            owner: Owner::Bot(bot.to_string()),
            id: id.to_string(),
        });
    }
    Err(VaultError::InvalidReference(
        "vault references must be vault:user/<id> or vault:bot/<bot>/<id>".to_string(),
    ))
}

fn parse_keychain(rest: &str) -> Result<SecretRef, VaultError> {
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(VaultError::InvalidReference(
            "the keychain reference needs a service, a provider and at most one slot".to_string(),
        ));
    }
    if !is_configured_service(parts[0]) {
        return Err(VaultError::InvalidReference(format!(
            "keychain service {} is not Hutch's configured service",
            parts[0]
        )));
    }
    validate_segment("provider", parts[1])?;
    let slot = parts.get(2).map(|value| (*value).to_string());
    if let Some(slot) = &slot {
        validate_segment("slot", slot)?;
    }
    Ok(SecretRef::Keychain {
        service: parts[0].to_string(),
        provider: parts[1].to_string(),
        slot,
    })
}

fn parse_file(rest: &str) -> Result<SecretRef, VaultError> {
    if rest.is_empty() {
        return Err(VaultError::InvalidReference(
            "the file reference has no path".to_string(),
        ));
    }
    let path = PathBuf::from(rest);
    if !path.is_absolute() {
        return Err(VaultError::InvalidReference(
            "file references must be absolute paths".to_string(),
        ));
    }
    for component in path.components() {
        if matches!(component, Component::ParentDir | Component::CurDir) {
            return Err(VaultError::InvalidReference(
                "file references must not contain . or .. path segments".to_string(),
            ));
        }
    }
    Ok(SecretRef::File { path })
}

fn parse_external(rest: &str) -> Result<SecretRef, VaultError> {
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() != 2 || parts.iter().any(|part| part.is_empty()) {
        return Err(VaultError::InvalidReference(
            "external references must be external:<provider>/<id>".to_string(),
        ));
    }
    validate_segment("external provider", parts[0])?;
    validate_segment("external identifier", parts[1])?;
    Ok(SecretRef::External {
        provider: parts[0].to_string(),
        id: parts[1].to_string(),
    })
}

fn is_configured_service(service: &str) -> bool {
    service == "hutch" || service == crate::setup::catalog::keychain_service()
}
