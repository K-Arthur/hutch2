use crate::json::Json;

use super::shape::{
    require, require_bool, require_enum, require_integer, require_object, require_string,
};

pub(super) fn validate_run_started_extras(payload: &Json) -> Result<(), String> {
    let context = "run.started";
    if payload.get("execution_mode").is_some() {
        require_enum(
            payload,
            "execution_mode",
            &["standard", "persistent"],
            context,
        )?;
    }
    match payload.get("persistent") {
        None | Some(Json::Null) => Ok(()),
        Some(value) => validate_persistent_plan(value),
    }
}

fn validate_persistent_plan(value: &Json) -> Result<(), String> {
    let context = "run.started persistent";
    require_object(value, context)?;
    match value.get("chain") {
        Some(Json::String(_)) | Some(Json::Null) | None => {}
        Some(_) => return Err(format!("{context}: chain must be a string or null")),
    }
    require_enum(
        value,
        "state_chaining",
        &["previous_response_id", "continuation_loop"],
        context,
    )?;
    require_bool(value, "store", context)?;
    if let Some(plan) = value.get("verification_plan")
        && !matches!(plan, Json::Null)
    {
        require_object(plan, "run.started persistent.verification_plan")?;
    }
    Ok(())
}

pub(super) fn validate_run_ended_extras(payload: &Json) -> Result<(), String> {
    let context = "run.ended";
    match payload.get("persistent_steps") {
        None | Some(Json::Null) => {}
        Some(Json::Int(value)) if *value >= 0 => {}
        Some(_) => {
            return Err(format!(
                "{context}: persistent_steps must be an integer or null"
            ));
        }
    }
    match payload.get("verification") {
        None | Some(Json::Null) => Ok(()),
        Some(value) => validate_verification_summary(value),
    }
}

pub(super) fn validate_verification_summary(value: &Json) -> Result<(), String> {
    let context = "run.ended verification";
    require_object(value, context)?;
    require_bool(value, "required", context)?;
    require_bool(value, "verified", context)?;
    require_enum(
        value,
        "basis",
        &["deterministic", "model_checked", "unavailable"],
        context,
    )?;
    require_integer(value, "attempts", 0, context)?;
    require_integer(value, "checks_passed", 0, context)?;
    require_integer(value, "checks_failed", 0, context)?;
    Ok(())
}

pub(super) fn validate_persistent_step(payload: &Json) -> Result<(), String> {
    let context = "persistent.step";
    require_integer(payload, "turn", 1, context)?;
    require_enum(
        payload,
        "state_chaining",
        &["previous_response_id", "continuation_loop"],
        context,
    )?;
    match payload.get("response_id") {
        Some(Json::String(_)) | Some(Json::Null) => {}
        _ => return Err(format!("{context}: response_id must be a string or null")),
    }
    require_bool(payload, "store", context)?;
    require_bool(payload, "completed", context)?;
    require_string(payload, "content", context)?;
    match payload.get("usage") {
        Some(Json::Null) => {}
        Some(Json::Object(_)) => {}
        _ => return Err(format!("{context}: usage must be an object or null")),
    }
    match payload.get("verified") {
        Some(Json::Bool(_)) | Some(Json::Null) => {}
        _ => return Err(format!("{context}: verified must be a boolean or null")),
    }
    require_string(payload, "recorded_at", context)?;
    Ok(())
}

pub(super) fn validate_verification_check(payload: &Json) -> Result<(), String> {
    let context = "verification.check";
    require_integer(payload, "attempt", 1, context)?;
    require_integer(payload, "step", 1, context)?;
    require_bool(payload, "passed", context)?;
    require_enum(
        payload,
        "basis",
        &["deterministic", "model_checked", "unavailable"],
        context,
    )?;
    let checks = require(payload, "checks", context)?
        .as_array()
        .ok_or_else(|| format!("{context}: checks must be an array"))?;
    for check in checks {
        validate_check_item(check)?;
    }
    require_string(payload, "summary", context)?;
    require_string(payload, "recorded_at", context)?;
    Ok(())
}

fn validate_check_item(check: &Json) -> Result<(), String> {
    let context = "verification.check item";
    require_object(check, context)?;
    require_enum(check, "kind", &["command", "file_exists"], context)?;
    require_bool(check, "passed", context)?;
    match check.get("command") {
        None | Some(Json::Null) => {}
        Some(Json::Array(items)) => {
            if items.iter().any(|item| item.as_str().is_none()) {
                return Err(format!("{context}: command items must be strings"));
            }
        }
        Some(_) => return Err(format!("{context}: command must be an array or null")),
    }
    match check.get("path") {
        None | Some(Json::Null) | Some(Json::String(_)) => {}
        Some(_) => return Err(format!("{context}: path must be a string or null")),
    }
    match check.get("exit_code") {
        None | Some(Json::Null) | Some(Json::Int(_)) => {}
        Some(_) => return Err(format!("{context}: exit_code must be an integer or null")),
    }
    require_string(check, "output_tail", context)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::validate_event;
    use crate::json::{self, Json};

    #[test]
    fn accepts_v15_conformance_records() {
        for line in include_str!("../../../../contracts/conformance/v1.5-records.jsonl").lines() {
            if line.trim().is_empty() {
                continue;
            }
            let record = json::parse(line).expect("record json");
            validate_event(&record).expect("v1.5 record");
        }
        let step = json::parse(
            r#"{"event_id":"evt-1","schema_version":"1.5.0","store_seq":1,"run_id":"run-1","run_seq":1,"session_id":"s","type":"persistent.step","occurred_at":"2026-12-23T00:00:00Z","recorded_at":"2026-12-23T00:00:00Z","source":{"kind":"hutch","ref":"hutch:persistent","seq":null,"direction":null},"payload":{"turn":1,"state_chaining":"continuation_loop","response_id":null,"store":false,"completed":true,"content":"ok","usage":null,"verified":null,"recorded_at":"2026-12-23T00:00:00Z"}}"#,
        )
        .expect("step");
        validate_event(&step).expect("valid persistent step");
        let mut bad = step;
        if let Json::Object(entries) = &mut bad
            && let Some((_, payload)) = entries.iter_mut().find(|(key, _)| key == "payload")
            && let Json::Object(fields) = payload
            && let Some((_, verified)) = fields.iter_mut().find(|(key, _)| key == "verified")
        {
            *verified = Json::string("yes");
        }
        assert!(validate_event(&bad).is_err());
    }
}
