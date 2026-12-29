//! An assistant's webhook trigger (Figma AI05): its address, whether it has
//! a token of its own, its last deliveries, and making or removing that
//! token. A token is handed back once, when it is made, and this app keeps
//! it nowhere; the daemon keeps only a digest.

use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::commands_media::encode_segment;

const TIMEOUT: Duration = Duration::from_secs(5);
const DELIVERIES: u32 = 20;

pub fn hook_view(client: &DaemonClient, bot_id: &str, path: &str) -> Result<Value, String> {
    let path = checked(bot_id, path)?;
    let listed = client.get("/v1/hooks", TIMEOUT)?;
    let hook = listed
        .as_array()
        .and_then(|hooks| {
            hooks.iter().find(|hook| {
                text(hook, "bot_id") == Some(bot_id) && text(hook, "path") == Some(path.as_str())
            })
        })
        .ok_or_else(|| format!("This assistant has no webhook trigger on {path}."))?;
    let target = format!(
        "/v1/hooks/deliveries?path={}&limit={DELIVERIES}",
        encode_segment(&path)
    );
    let deliveries = match client.get(&target, TIMEOUT)? {
        Value::Array(items) => items,
        _ => {
            return Err(
                "The daemon sent the deliveries in a shape this app does not understand."
                    .to_string(),
            );
        }
    };
    let inbound = text(hook, "inbound_path").unwrap_or_default();
    Ok(json!({
        "bot_id": bot_id,
        "path": path,
        "address": format!("{}{inbound}", client.base_url().trim_end_matches('/')),
        "token_set": hook.get("token_set").and_then(Value::as_bool).unwrap_or(false),
        "token_created_at": hook.get("token_created_at").cloned().unwrap_or(Value::Null),
        "deliveries": deliveries.iter().map(delivery).collect::<Vec<_>>(),
    }))
}

/// Makes the trigger's token, or replaces it. `key` is the caller's
/// Idempotency-Key, so a retry of one press does not make two tokens.
pub fn issue_token(
    client: &DaemonClient,
    bot_id: &str,
    path: &str,
    key: &str,
) -> Result<Value, String> {
    let path = checked(bot_id, path)?;
    let body = json!({ "bot_id": bot_id, "path": path });
    let answer = client
        .request_keyed("POST", "/v1/hooks/token", Some(&body), TIMEOUT, Some(key))
        .map_err(|problem| problem.text())?;
    if answer.get("replayed").and_then(Value::as_bool) == Some(true) {
        return Err(
            "This token was already shown once and is not shown again. Make a new one to see it."
                .to_string(),
        );
    }
    Ok(answer)
}

pub fn revoke_token(client: &DaemonClient, bot_id: &str, path: &str) -> Result<Value, String> {
    let path = checked(bot_id, path)?;
    let target = format!(
        "/v1/hooks/token?bot_id={}&path={}",
        encode_segment(bot_id),
        encode_segment(&path)
    );
    client.request("DELETE", &target, None, TIMEOUT)
}

/// One list row per trigger of an assistant; a trigger follows the
/// assistant's pause, so its switch acts on the assistant.
pub fn trigger_rows(
    bot: &Value,
    id: &str,
    name: &str,
    resident: &str,
    (status, enabled): (&str, bool),
    rows: &mut Vec<Value>,
) {
    for (idx, trigger) in bot
        .get("triggers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let kind = trigger
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("event");
        let (schedule, hook_path) = trigger_words(kind, trigger);
        rows.push(json!({
            "id": format!("bot-trigger-{id}-{idx}"),
            "source": "trigger",
            "name": format!("{name} ({kind} trigger)"),
            "assistant_id": id,
            "assistant_name": name,
            "resident": resident,
            "schedule": schedule,
            "hook_path": hook_path,
            "status": status,
            "enabled": enabled,
            "toggle_scope": "assistant",
        }));
    }
}

/// How a trigger row reads in the list, and for a webhook its path.
pub fn trigger_words(kind: &str, trigger: &Value) -> (String, Option<String>) {
    let hook_path = (kind == "webhook")
        .then(|| text(trigger, "path"))
        .flatten()
        .map(|path| format!("/{}", path.trim().trim_start_matches('/')));
    match hook_path {
        Some(path) => (format!("When something posts to /hooks{path}"), Some(path)),
        None => (format!("When {kind} fires"), None),
    }
}

fn delivery(entry: &Value) -> Value {
    let status = text(entry, "status").unwrap_or_default();
    let code = text(entry, "code").unwrap_or_default();
    let (outcome, tone) = match (status, code) {
        ("token_issued", _) => ("Token made".to_string(), "quiet"),
        ("token_revoked", _) => ("Token removed".to_string(), "quiet"),
        ("accepted", _) => ("Accepted".to_string(), "ok"),
        ("duplicate", _) => ("Duplicate, ignored".to_string(), "quiet"),
        (_, "payload_too_large") => ("Too large".to_string(), "bad"),
        (_, "invalid_hook_token") => ("Refused: wrong token".to_string(), "bad"),
        (_, "hook_token_required") => ("Refused: no token".to_string(), "bad"),
        (_, "token_in_query") => ("Refused: token in the address".to_string(), "bad"),
        (_, "trigger_failed") => ("Assistant could not start".to_string(), "bad"),
        (_, "") => (format!("Refused ({status})"), "bad"),
        (_, code) => (format!("Refused: {code}"), "bad"),
    };
    json!({
        "at": entry.get("received_at"),
        "outcome": outcome,
        "tone": tone,
        "bytes": entry.get("bytes"),
        "key": entry.get("idempotency_key_sha256").is_some(),
        "change": text(entry, "route") == Some("token"),
    })
}

/// The trigger's path with its leading slash, if the id and path are plain
/// enough that they cannot name anything but a trigger.
fn checked(bot_id: &str, path: &str) -> Result<String, String> {
    let id_ok = bot_id
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        && bot_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let trimmed = path.trim();
    let path = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    let path_ok = path.len() > 1
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '~'))
        && !path.split('/').any(|segment| segment == "..");
    if id_ok && path_ok {
        Ok(path)
    } else {
        Err("This webhook trigger's assistant or path is not one this app will send.".to_string())
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(test)]
#[path = "real_hooks_tests.rs"]
mod tests;
