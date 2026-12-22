use crate::json::Json;

pub(super) fn require<'a>(value: &'a Json, key: &str, context: &str) -> Result<&'a Json, String> {
    value
        .get(key)
        .ok_or_else(|| format!("{context}: missing {key}"))
}

pub(super) fn require_object(value: &Json, context: &str) -> Result<(), String> {
    if value.as_object().is_some() {
        Ok(())
    } else {
        Err(format!("{context}: must be an object"))
    }
}

pub(super) fn require_string(value: &Json, key: &str, context: &str) -> Result<(), String> {
    match value.get(key) {
        Some(Json::String(_)) => Ok(()),
        Some(_) => Err(format!("{context}: {key} must be a string")),
        None => Err(format!("{context}: missing {key}")),
    }
}

pub(super) fn require_nonempty(value: &Json, key: &str, context: &str) -> Result<(), String> {
    match value.get(key) {
        Some(Json::String(text)) if !text.is_empty() => Ok(()),
        Some(Json::String(_)) => Err(format!("{context}: {key} must not be empty")),
        Some(_) => Err(format!("{context}: {key} must be a string")),
        None => Err(format!("{context}: missing {key}")),
    }
}

pub(super) fn require_nullable_string(
    value: &Json,
    key: &str,
    context: &str,
) -> Result<(), String> {
    match value.get(key) {
        Some(Json::String(_)) | Some(Json::Null) => Ok(()),
        Some(_) => Err(format!("{context}: {key} must be a string or null")),
        None => Err(format!("{context}: missing {key}")),
    }
}

pub(super) fn optional_nullable_string(
    value: &Json,
    key: &str,
    context: &str,
) -> Result<(), String> {
    match value.get(key) {
        None | Some(Json::Null) | Some(Json::String(_)) => Ok(()),
        Some(_) => Err(format!("{context}: {key} must be a string or null")),
    }
}

pub(super) fn require_bool(value: &Json, key: &str, context: &str) -> Result<bool, String> {
    value
        .get(key)
        .and_then(Json::as_bool)
        .ok_or_else(|| format!("{context}: {key} must be a boolean"))
}

pub(super) fn require_integer(
    value: &Json,
    key: &str,
    min: i64,
    context: &str,
) -> Result<(), String> {
    match value.get(key).and_then(Json::as_i64) {
        Some(number) if number >= min => Ok(()),
        Some(_) => Err(format!("{context}: {key} must be at least {min}")),
        None => Err(format!("{context}: {key} must be an integer")),
    }
}

pub(super) fn require_nullable_integer(
    value: &Json,
    key: &str,
    context: &str,
) -> Result<(), String> {
    match value.get(key) {
        Some(Json::Null) | Some(Json::Int(_)) => Ok(()),
        Some(_) => Err(format!("{context}: {key} must be an integer or null")),
        None => Err(format!("{context}: missing {key}")),
    }
}

pub(super) fn require_number(
    value: &Json,
    key: &str,
    min: f64,
    context: &str,
) -> Result<(), String> {
    match value.get(key).and_then(Json::as_f64) {
        Some(number) if number >= min => Ok(()),
        Some(_) => Err(format!("{context}: {key} must be at least {min}")),
        None => Err(format!("{context}: {key} must be a number")),
    }
}

pub(super) fn require_nullable_number(
    value: &Json,
    key: &str,
    context: &str,
) -> Result<(), String> {
    match value.get(key) {
        Some(Json::Null) => Ok(()),
        Some(Json::Int(number)) if *number >= 0 => Ok(()),
        Some(Json::Float(number)) if *number >= 0.0 => Ok(()),
        Some(_) => Err(format!(
            "{context}: {key} must be a non-negative number or null"
        )),
        None => Err(format!("{context}: missing {key}")),
    }
}

pub(super) fn optional_nullable_number(
    value: &Json,
    key: &str,
    context: &str,
) -> Result<(), String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(()),
        Some(Json::Int(number)) if *number >= 0 => Ok(()),
        Some(Json::Float(number)) if number.is_finite() && *number >= 0.0 => Ok(()),
        Some(_) => Err(format!(
            "{context}: {key} must be a non-negative number or null"
        )),
    }
}

pub(super) fn require_const(
    value: &Json,
    key: &str,
    expected: &str,
    context: &str,
) -> Result<(), String> {
    match value.get(key).and_then(Json::as_str) {
        Some(actual) if actual == expected => Ok(()),
        Some(_) => Err(format!("{context}: {key} must be {expected}")),
        None => Err(format!("{context}: missing {key}")),
    }
}

pub(super) fn require_enum(
    value: &Json,
    key: &str,
    allowed: &[&str],
    context: &str,
) -> Result<(), String> {
    match value.get(key).and_then(Json::as_str) {
        Some(actual) if allowed.contains(&actual) => Ok(()),
        Some(actual) => Err(format!("{context}: {key} has unknown value {actual}")),
        None => Err(format!("{context}: {key} must be a string")),
    }
}

pub(super) fn require_enum_array(
    value: &Json,
    key: &str,
    allowed: &[&str],
    context: &str,
) -> Result<(), String> {
    let items = value
        .get(key)
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{context}: {key} must be an array"))?;
    for item in items {
        match item.as_str() {
            Some(text) if allowed.contains(&text) => {}
            Some(text) => return Err(format!("{context}: {key} has unknown value {text}")),
            None => return Err(format!("{context}: {key} items must be strings")),
        }
    }
    Ok(())
}
