//! Strict JSON parsing for relay subscription store records.

use crate::json::Json;

use super::relay_store::RelaySubscription;

pub(super) fn parse_subscription(value: &Json) -> Result<RelaySubscription, String> {
    let malformed = || "the relay subscription store is malformed".to_string();
    let object = value.as_object().ok_or_else(malformed)?;
    validate_object_fields(object)?;
    let verified_at = match value.get("verified_at") {
        None => None,
        Some(_) => Some(field(value, "verified_at")?),
    };
    Ok(RelaySubscription {
        id: field(value, "id")?,
        device_id: field(value, "device_id")?,
        provider: field(value, "provider")?,
        app: field(value, "app")?,
        environment: field(value, "environment")?,
        endpoint: field(value, "endpoint")?,
        device_public_key: field(value, "device_public_key")?,
        auth_secret: field(value, "auth_secret")?,
        created_at: field(value, "created_at")?,
        last_seen: field(value, "last_seen")?,
        verified_at,
    })
}

fn validate_object_fields(object: &[(String, Json)]) -> Result<(), String> {
    if !(10..=11).contains(&object.len()) {
        return Err("the relay subscription store is malformed".to_string());
    }
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "id" | "device_id"
                | "provider"
                | "app"
                | "environment"
                | "endpoint"
                | "device_public_key"
                | "auth_secret"
                | "created_at"
                | "last_seen"
                | "verified_at"
        ) {
            return Err("the relay subscription store is malformed".to_string());
        }
    }
    Ok(())
}

fn field(value: &Json, name: &str) -> Result<String, String> {
    value
        .get(name)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| "the relay subscription store is malformed".to_string())
}
