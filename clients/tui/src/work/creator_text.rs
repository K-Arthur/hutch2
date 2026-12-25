//! Small JSON readers shared by the Creator models. A missing field reads as
//! empty or zero here; callers that must tell "absent" from "zero" read the
//! `Value` themselves.

use serde_json::Value;

pub fn str_at<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn str_field(value: &Value, key: &str) -> String {
    str_at(value, key).to_string()
}

pub fn u64_field(value: &Value, key: &str) -> u64 {
    value
        .get(key)
        .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0) as u64)))
        .unwrap_or(0)
}
