//! Cap read and write route. The policy file is the cap source of truth;
//! a write validates through the policy crate and rewrites only `caps`,
//! preserving every other policy field atomically.

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_policy::{ActionClass, Caps};

use crate::json::{self, Json};

use super::problem::Problem;
use super::{ChannelState, http, lock, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    match request.method.as_str() {
        "GET" => {
            let body = read_view(state)?;
            routes::respond(stream, 200, &body);
            Ok(())
        }
        "PUT" | "PATCH" => write_caps(state, request, stream),
        _ => {
            routes::respond_problem(
                stream,
                405,
                Problem::new("method_not_allowed", "use GET or PUT for /v1/policy/caps"),
            );
            Ok(())
        }
    }
}

fn write_caps(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Some(key) = request.header("idempotency-key") else {
        return reject(
            stream,
            400,
            "idempotency_key_required",
            "Idempotency-Key is required",
        );
    };
    if key.len() < 8 {
        return reject(
            stream,
            400,
            "idempotency_key_invalid",
            "Idempotency-Key must be at least 8 characters",
        );
    }
    if let Some(previous) = lock(&state.cap_writes).get(key).cloned() {
        routes::respond(stream, 200, &previous);
        return Ok(());
    }
    let body = match request.json() {
        Ok(value) => value,
        Err(error) => return reject(stream, 400, "invalid_json", error.to_string()),
    };
    let caps = match parse_body(&body) {
        Ok(caps) => caps,
        Err(message) => return reject(stream, 400, "invalid_caps", message),
    };
    let path = match policy_path(state) {
        Ok(path) => path,
        Err(message) => return reject(stream, 502, "policy_path_unavailable", message),
    };
    if let Err(message) = rewrite_caps(&path, &caps) {
        let status = if message.starts_with("policy_unavailable") {
            409
        } else {
            500
        };
        return reject(stream, status, "cap_write_failed", message);
    }
    if let Err(message) = reload_policy(state) {
        return reject(stream, 502, "policy_reload_failed", message);
    }
    let response = view_json(true, None, &caps);
    lock(&state.cap_writes).insert(key.to_string(), response.clone());
    routes::respond(stream, 200, &response);
    Ok(())
}

fn reject(
    stream: &mut TcpStream,
    status: u16,
    code: &str,
    message: impl Into<String>,
) -> Result<(), String> {
    routes::respond_problem(
        stream,
        status,
        Problem::new(code, message).retryable(status >= 500),
    );
    Ok(())
}

fn reload_policy(state: &Arc<ChannelState>) -> Result<(), String> {
    let supervisor = routes::supervisor(state)?;
    supervisor.reload_policy();
    Ok(())
}

fn policy_path(state: &Arc<ChannelState>) -> Result<PathBuf, String> {
    let store = routes::store(state)?;
    let transcript = store.path();
    let app_data = transcript
        .parent()
        .and_then(|directory| directory.parent())
        .ok_or_else(|| "cannot derive the app-data directory from the store path".to_string())?;
    Ok(app_data.join("policy").join("policy.json"))
}

fn read_view(state: &Arc<ChannelState>) -> Result<Json, String> {
    let path = policy_path(state)?;
    let document = match read_policy(&path) {
        Ok(document) => document,
        Err(reason) => return Ok(unavailable_view(&reason)),
    };
    match extract_caps(&document) {
        Ok(caps) => Ok(view_json(true, None, &caps)),
        Err(reason) => Ok(unavailable_view(&reason)),
    }
}

fn unavailable_view(reason: &str) -> Json {
    view_json(false, Some(reason), &Caps::none())
}

fn view_json(available: bool, reason: Option<&str>, caps: &Caps) -> Json {
    Json::object(vec![
        ("available", Json::from(available)),
        ("unavailable_reason", Json::from(reason.map(str::to_string))),
        ("caps", caps_json(caps)),
    ])
}

fn caps_json(caps: &Caps) -> Json {
    let classes = caps
        .per_action_class_usd
        .iter()
        .map(|(class, amount)| (class.as_str().to_string(), Json::from(*amount)))
        .collect();
    Json::object(vec![
        ("per_run_usd", Json::from(caps.per_run_usd)),
        ("per_day_usd", Json::from(caps.per_day_usd)),
        ("per_action_class_usd", Json::Object(classes)),
    ])
}

fn read_policy(path: &Path) -> Result<Json, String> {
    let text = std::fs::read_to_string(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => {
            format!(
                "policy_unavailable: policy.json is missing at {}",
                path.display()
            )
        }
        _ => format!("policy_unavailable: cannot read policy.json: {error}"),
    })?;
    json::parse(&text)
        .map_err(|error| format!("policy_unavailable: policy.json is malformed: {error}"))
}

fn extract_caps(document: &Json) -> Result<Caps, String> {
    let Some(caps) = document.get("caps") else {
        return Ok(Caps::none());
    };
    let mut parsed = Caps::none();
    parsed.per_run_usd = optional_cap(caps, "per_run_usd")?;
    parsed.per_day_usd = optional_cap(caps, "per_day_usd")?;
    if let Some(classes) = caps.get("per_action_class_usd") {
        let entries = classes
            .as_object()
            .ok_or_else(|| "policy caps.per_action_class_usd must be an object".to_string())?;
        for (name, amount) in entries {
            let class = ActionClass::parse(name)
                .ok_or_else(|| format!("policy caps has unknown class {name}"))?;
            let amount = amount
                .as_f64()
                .ok_or_else(|| format!("policy cap for {name} must be a number"))?;
            parsed.per_action_class_usd.insert(class, amount);
        }
    }
    parsed.validate()?;
    Ok(parsed)
}

fn optional_cap(caps: &Json, key: &str) -> Result<Option<f64>, String> {
    match caps.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("policy caps.{key} must be a number")),
    }
}

fn parse_body(body: &Json) -> Result<Caps, String> {
    let entries = body
        .as_object()
        .ok_or_else(|| "the caps body must be a JSON object".to_string())?;
    for (key, _) in entries {
        if !matches!(
            key.as_str(),
            "per_run_usd" | "per_day_usd" | "per_action_class_usd"
        ) {
            return Err(format!("unknown caps field {key}"));
        }
    }
    let mut caps = Caps::none();
    caps.per_run_usd = optional_cap(body, "per_run_usd")?;
    caps.per_day_usd = optional_cap(body, "per_day_usd")?;
    if let Some(classes) = body.get("per_action_class_usd")
        && !matches!(classes, Json::Null)
    {
        let items = classes
            .as_object()
            .ok_or_else(|| "per_action_class_usd must be an object".to_string())?;
        for (name, amount) in items {
            let class =
                ActionClass::parse(name).ok_or_else(|| format!("unknown action class {name}"))?;
            if matches!(amount, Json::Null) {
                continue;
            }
            let value = amount
                .as_f64()
                .ok_or_else(|| format!("cap for {name} must be a number or null"))?;
            caps.per_action_class_usd.insert(class, value);
        }
    }
    caps.validate()?;
    Ok(caps)
}

fn rewrite_caps(path: &Path, caps: &Caps) -> Result<(), String> {
    let mut document = read_policy(path)?;
    let Json::Object(entries) = &mut document else {
        return Err("policy_unavailable: policy.json is not a JSON object".to_string());
    };
    let replacement = caps_json(caps);
    match entries.iter_mut().find(|(key, _)| key == "caps") {
        Some((_, value)) => *value = replacement,
        None => entries.push(("caps".to_string(), replacement)),
    }
    let text = format!("{document}\n");
    crate::supervisor::paths::write_atomic(path, &text)
        .map_err(|error| format!("cannot write policy.json: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_policy(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "hutch-caps-{name}-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        std::fs::create_dir_all(directory.join("policy")).expect("policy dir");
        directory.join("policy").join("policy.json")
    }

    #[test]
    fn parse_body_validates_numbers_and_classes() {
        let parsed = parse_body(&json::parse(
            r#"{"per_run_usd":0.5,"per_day_usd":null,"per_action_class_usd":{"delete":0.0001,"send":null}}"#,
        ).expect("json"))
        .expect("caps");
        assert_eq!(parsed.per_run_usd, Some(0.5));
        assert_eq!(parsed.per_day_usd, None);
        assert_eq!(parsed.per_action_class_usd.len(), 1);
        assert!(parse_body(&json::parse(r#"{"per_run_usd":-1}"#).expect("json")).is_err());
        assert!(
            parse_body(&json::parse(r#"{"per_action_class_usd":{"bogus":1}}"#).expect("json"))
                .is_err()
        );
        assert!(parse_body(&json::parse(r#"{"extra":1}"#).expect("json")).is_err());
    }

    #[test]
    fn rewrite_preserves_every_other_policy_field() {
        let path = temp_policy("preserve");
        std::fs::write(
            &path,
            r#"{"policy_version":"1.0.0","workspace":"/tmp/ws","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{"commands":[{"id":"rm","value":"rm"}]},"caps":{"per_run_usd":1.0}}"#,
        )
        .expect("write");
        let mut caps = Caps::none();
        caps.per_day_usd = Some(0.25);
        caps.per_action_class_usd.insert(ActionClass::Delete, 0.01);
        rewrite_caps(&path, &caps).expect("rewrite");
        let document = read_policy(&path).expect("read");
        assert_eq!(
            document.get("workspace").and_then(Json::as_str),
            Some("/tmp/ws")
        );
        assert_eq!(
            document
                .get("allowlists")
                .and_then(|value| value.get("commands"))
                .and_then(Json::as_array)
                .map(<[Json]>::len),
            Some(1)
        );
        let read_back = extract_caps(&document).expect("caps");
        assert_eq!(read_back.per_run_usd, None);
        assert_eq!(read_back.per_day_usd, Some(0.25));
        assert_eq!(read_back.per_action_class_usd.len(), 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn missing_policy_is_unavailable_and_never_created() {
        let path = temp_policy("missing");
        let document = read_policy(&path).expect_err("missing");
        assert!(document.starts_with("policy_unavailable"));
        let mut caps = Caps::none();
        caps.per_run_usd = Some(1.0);
        assert!(rewrite_caps(&path, &caps).is_err());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }
}
