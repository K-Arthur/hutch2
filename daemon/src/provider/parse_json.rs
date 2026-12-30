use crate::json::Json;

pub(super) fn check_keys(value: &Json, allowed: &[&str], context: &str) -> Result<(), String> {
    let entries = value
        .as_object()
        .ok_or_else(|| format!("{context} must be an object"))?;
    for (key, _) in entries {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{context}: unknown field {key}"));
        }
    }
    Ok(())
}

pub(super) fn required_object<'a>(
    value: &'a Json,
    key: &str,
    context: &str,
) -> Result<&'a Json, String> {
    value
        .get(key)
        .ok_or_else(|| format!("{context}: missing {key}"))
}

pub(super) fn required_str<'a>(
    value: &'a Json,
    key: &str,
    context: &str,
) -> Result<&'a str, String> {
    match value.get(key) {
        Some(Json::String(text)) if !text.is_empty() => Ok(text),
        Some(Json::String(_)) => Err(format!("{context}: {key} must not be empty")),
        Some(_) => Err(format!("{context}: {key} must be a string")),
        None => Err(format!("{context}: missing {key}")),
    }
}

pub(super) fn optional_str<'a>(
    value: &'a Json,
    key: &str,
    context: &str,
) -> Result<Option<&'a str>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("{context}: {key} must be a string or null")),
    }
}

pub(super) fn required_bool(value: &Json, key: &str, context: &str) -> Result<bool, String> {
    value
        .get(key)
        .and_then(Json::as_bool)
        .ok_or_else(|| format!("{context}: {key} must be a boolean"))
}

pub(super) fn optional_bool(
    value: &Json,
    key: &str,
    context: &str,
) -> Result<Option<bool>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{context}: {key} must be a boolean")),
    }
}

pub(super) fn required_f64(value: &Json, key: &str, context: &str) -> Result<f64, String> {
    match value.get(key).and_then(Json::as_f64) {
        Some(number) => Ok(number),
        None => Err(format!("{context}: {key} must be a number")),
    }
}

pub(super) fn optional_f64(value: &Json, key: &str, context: &str) -> Result<Option<f64>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(number) => number
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("{context}: {key} must be a number or null")),
    }
}

pub(super) fn required_u32(value: &Json, key: &str, context: &str) -> Result<u32, String> {
    match value.get(key).and_then(Json::as_u64) {
        Some(number) => {
            u32::try_from(number).map_err(|_| format!("{context}: {key} is too large for 32 bits"))
        }
        None => Err(format!("{context}: {key} must be a non-negative integer")),
    }
}

pub(super) fn optional_u32(value: &Json, key: &str, context: &str) -> Result<Option<u32>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(number) => number
            .as_u64()
            .map(u32::try_from)
            .transpose()
            .map_err(|_| format!("{context}: {key} is too large for 32 bits"))
            .and_then(|value| {
                value
                    .map(Some)
                    .ok_or_else(|| format!("{context}: {key} must be a non-negative integer"))
            }),
    }
}

pub(super) fn string_array(value: &Json, key: &str, context: &str) -> Result<Vec<String>, String> {
    let items = value
        .get(key)
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{context}: {key} must be an array"))?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item
            .as_str()
            .ok_or_else(|| format!("{context}: {key} items must be strings"))?;
        out.push(text.to_string());
    }
    Ok(out)
}

pub(super) fn required_enum<T>(
    value: &Json,
    key: &str,
    context: &str,
    parser: fn(&str) -> Result<T, String>,
) -> Result<T, String> {
    let text = required_str(value, key, context)?;
    parser(text).map_err(|error| format!("{context}: {key}: {error}"))
}

pub(super) fn optional_string_array(
    value: &Json,
    key: &str,
    context: &str,
) -> Result<Vec<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(item) if item.as_array().is_some() => string_array(value, key, context),
        Some(_) => Err(format!("{context}: {key} must be an array")),
    }
}

pub(super) fn enum_array(
    value: &Json,
    key: &str,
    context: &str,
    allowed: &[&str],
) -> Result<Vec<String>, String> {
    let items = string_array(value, key, context)?;
    for item in &items {
        if !allowed.contains(&item.as_str()) {
            return Err(format!("{context}: {key} has unknown value {item}"));
        }
    }
    Ok(items)
}

pub(super) fn parse_headers(value: &Json) -> Result<Vec<(String, String)>, String> {
    let Some(field) = value.get("headers") else {
        return Ok(Vec::new());
    };
    if matches!(field, Json::Null) {
        return Ok(Vec::new());
    }
    let entries = field
        .as_object()
        .ok_or_else(|| "provider.headers must be an object".to_string())?;
    if entries.len() > 32 {
        return Err("provider.headers supports at most 32 headers".to_string());
    }
    let mut headers = Vec::with_capacity(entries.len());
    for (name, value) in entries {
        let text = value
            .as_str()
            .ok_or_else(|| format!("provider.headers.{name} must be a string"))?;
        super::auth_header::validate_custom_header(name, text)?;
        headers.push((name.clone(), text.to_string()));
    }
    Ok(headers)
}
