//! Validation and private persistence for the relay subscription store.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use crate::json::{self, Json};
use crate::time::{parse_millis, unix_millis};

use super::hex;
use super::relay_store::{RelayStoreError, RelaySubscription};
use super::relay_store_parse::parse_subscription;

const MAX_UNSEEN_SECONDS: i64 = 30 * 24 * 60 * 60;
const SECRET_BYTES: usize = 16;
const PUBLIC_KEY_BYTES: usize = 65;

pub(super) fn prune_expired(
    subscriptions: &mut Vec<RelaySubscription>,
    now_ms: u128,
    changed: &mut bool,
) {
    let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
    let before = subscriptions.len();
    subscriptions.retain(|subscription| {
        parse_millis(&subscription.last_seen)
            .map(|seen| now.saturating_sub(seen) <= MAX_UNSEEN_SECONDS.saturating_mul(1000))
            .unwrap_or(false)
    });
    *changed = *changed || subscriptions.len() != before;
}

pub(super) fn validate_subscription(
    subscription: &RelaySubscription,
) -> Result<(), RelayStoreError> {
    let invalid = |message: &str| RelayStoreError::Invalid(message.to_string());
    if !subscription.id.starts_with("sub-") || !hex::is_hex_bytes(&subscription.id[4..], 16) {
        return Err(invalid("the subscription id is malformed"));
    }
    if subscription.device_id.is_empty() || subscription.device_id.len() > 128 {
        return Err(invalid("the subscription device id is malformed"));
    }
    if !matches!(subscription.provider.as_str(), "fcm" | "apns") {
        return Err(invalid("the subscription provider is unknown"));
    }
    validate_label(&subscription.app, 128)?;
    validate_label(&subscription.environment, 32)?;
    validate_endpoint(&subscription.endpoint)?;
    validate_keys(subscription)?;
    if parse_millis(&subscription.created_at).is_none()
        || parse_millis(&subscription.last_seen).is_none()
        || subscription
            .verified_at
            .as_deref()
            .is_some_and(|value| parse_millis(value).is_none())
    {
        return Err(invalid("the subscription timestamps are malformed"));
    }
    Ok(())
}

fn validate_endpoint(endpoint: &str) -> Result<(), RelayStoreError> {
    let valid = endpoint.len() <= 4096
        && (endpoint.starts_with("http://") || endpoint.starts_with("https://"))
        && endpoint.bytes().all(|byte| (0x21..=0x7e).contains(&byte));
    if !valid {
        return Err(RelayStoreError::Invalid(
            "the subscription endpoint is malformed".to_string(),
        ));
    }
    Ok(())
}

fn validate_keys(subscription: &RelaySubscription) -> Result<(), RelayStoreError> {
    if !hex::is_hex_bytes(&subscription.device_public_key, PUBLIC_KEY_BYTES) {
        return Err(RelayStoreError::Invalid(
            "the subscription public key is malformed".to_string(),
        ));
    }
    let public = hex::decode(&subscription.device_public_key).map_err(|_| {
        RelayStoreError::Invalid("the subscription public key is malformed".to_string())
    })?;
    if !hutch_push_crypto::validate_device_public_key(&public) {
        return Err(RelayStoreError::Invalid(
            "the subscription public key is not on P-256".to_string(),
        ));
    }
    if !hex::is_hex_bytes(&subscription.auth_secret, SECRET_BYTES) {
        return Err(RelayStoreError::Invalid(
            "the subscription auth secret is malformed".to_string(),
        ));
    }
    Ok(())
}

fn validate_label(value: &str, limit: usize) -> Result<(), RelayStoreError> {
    let valid = !value.is_empty()
        && value.len() <= limit
        && value
            .bytes()
            .all(|byte| (0x21..=0x7e).contains(&byte) && byte != b'/');
    if !valid {
        return Err(RelayStoreError::Invalid(
            "the subscription app or environment is malformed".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn load(path: &Path) -> Result<Vec<RelaySubscription>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!("cannot read the relay subscription store: {error}"));
        }
    };
    let value =
        json::parse(&text).map_err(|_| "the relay subscription store is malformed".to_string())?;
    let entries = value
        .get("subscriptions")
        .and_then(Json::as_array)
        .ok_or_else(|| "the relay subscription store has no subscriptions list".to_string())?;
    let mut subscriptions = Vec::with_capacity(entries.len());
    for entry in entries {
        let subscription = parse_subscription(entry)?;
        validate_subscription(&subscription).map_err(|error| error.to_string())?;
        subscriptions.push(subscription);
    }
    Ok(subscriptions)
}

pub(super) fn persist(path: &Path, subscriptions: &[RelaySubscription]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "the relay subscription store has no directory".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create the relay store directory: {error}"))?;
    let entries = subscriptions.iter().map(subscription_json).collect();
    let text = Json::object(vec![("subscriptions", Json::Array(entries))]).to_string();
    let temporary = path.with_extension(format!("tmp-{}-{}", std::process::id(), unix_millis()));
    write_private(&temporary, &text)?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("cannot replace the relay subscription store: {error}")
    })
}

fn subscription_json(subscription: &RelaySubscription) -> Json {
    let mut fields = vec![
        ("id".to_string(), Json::string(&subscription.id)),
        (
            "device_id".to_string(),
            Json::string(&subscription.device_id),
        ),
        ("provider".to_string(), Json::string(&subscription.provider)),
        ("app".to_string(), Json::string(&subscription.app)),
        (
            "environment".to_string(),
            Json::string(&subscription.environment),
        ),
        ("endpoint".to_string(), Json::string(&subscription.endpoint)),
        (
            "device_public_key".to_string(),
            Json::string(&subscription.device_public_key),
        ),
        (
            "auth_secret".to_string(),
            Json::string(&subscription.auth_secret),
        ),
        (
            "created_at".to_string(),
            Json::string(&subscription.created_at),
        ),
        (
            "last_seen".to_string(),
            Json::string(&subscription.last_seen),
        ),
    ];
    if let Some(verified_at) = &subscription.verified_at {
        fields.push(("verified_at".to_string(), Json::string(verified_at)));
    }
    Json::Object(fields)
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot create the relay subscription store: {error}"))?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("cannot write the relay subscription store: {error}"))
}
