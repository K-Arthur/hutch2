//! Validation of Vault record ids, owners, grants, labels and secret sizes.

use super::error::VaultError;
use super::record::{Grant, MAX_ID_LEN, MAX_LABEL_LEN, MAX_SECRET_BYTES};

pub fn validate_id(id: &str) -> Result<(), VaultError> {
    if id.is_empty()
        || id.len() > MAX_ID_LEN
        || !id.chars().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.')
        })
        || !id
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphanumeric())
    {
        return Err(VaultError::Invalid(
            "vault id must be 1-64 lowercase alphanumeric characters with . _ -".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_bot_id(bot: &str) -> Result<(), VaultError> {
    if bot.is_empty()
        || bot.len() > MAX_ID_LEN
        || !bot
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(VaultError::Invalid("the bot id is malformed".to_string()));
    }
    Ok(())
}

pub fn validate_service(service: &str) -> Result<(), VaultError> {
    if service.is_empty()
        || service.len() > MAX_ID_LEN
        || !service
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_'))
    {
        return Err(VaultError::Invalid(
            "the service grant is malformed".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_label(label: &str) -> Result<(), VaultError> {
    let trimmed = label.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_LABEL_LEN || trimmed.chars().any(char::is_control)
    {
        return Err(VaultError::Invalid(
            "vault label must be 1-128 visible characters".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_secret(secret: &str) -> Result<(), VaultError> {
    if secret.is_empty() {
        return Err(VaultError::Invalid(
            "refusing to store an empty secret".to_string(),
        ));
    }
    if secret.len() > MAX_SECRET_BYTES {
        return Err(VaultError::Invalid(format!(
            "the secret is too large (limit {MAX_SECRET_BYTES} bytes)"
        )));
    }
    Ok(())
}

pub fn validate_grants(grants: &[Grant]) -> Result<Vec<Grant>, VaultError> {
    let mut out = Vec::new();
    for grant in grants {
        let text = grant.as_str();
        match grant {
            Grant::Bot(bot) => validate_bot_id(bot)?,
            Grant::Service(service) => validate_service(service)?,
        }
        if !out.iter().any(|existing: &Grant| existing.as_str() == text) {
            out.push(grant.clone());
        }
    }
    out.sort_by_key(Grant::as_str);
    Ok(out)
}
