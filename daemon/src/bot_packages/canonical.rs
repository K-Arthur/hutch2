//! The exact bytes a bot package signature covers: the package without its
//! `signature`, every object's keys sorted, no whitespace. A file can be
//! pretty-printed or reordered and still verify; any change to a value fails.

use crate::json::Json;

/// The signed bytes of a package value.
pub fn canonical(package: &Json) -> String {
    let unsigned = match package {
        Json::Object(entries) => Json::Object(
            entries
                .iter()
                .filter(|(key, _)| key != "signature")
                .cloned()
                .collect(),
        ),
        other => other.clone(),
    };
    sorted(&unsigned).to_string()
}

/// SHA-256 of the signed bytes: what a review shows and an install accepts.
pub fn digest(package: &Json) -> String {
    crate::sha256::sha256_hex(canonical(package).as_bytes())
}

/// The value with every object's keys sorted, for comparing values whose
/// key order may differ after a JSON round trip.
pub fn sorted(value: &Json) -> Json {
    match value {
        Json::Object(entries) => {
            let mut items: Vec<(String, Json)> = entries
                .iter()
                .map(|(key, item)| (key.clone(), sorted(item)))
                .collect();
            items.sort_by(|left, right| left.0.cmp(&right.0));
            Json::Object(items)
        }
        Json::Array(items) => Json::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

/// A key twice in one object could show one value in review and sign
/// another, so a package with one is refused.
pub fn has_duplicate_keys(value: &Json) -> bool {
    match value {
        Json::Object(entries) => {
            let mut keys: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
            keys.sort_unstable();
            let before = keys.len();
            keys.dedup();
            keys.len() != before || entries.iter().any(|(_, item)| has_duplicate_keys(item))
        }
        Json::Array(items) => items.iter().any(has_duplicate_keys),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn key_order_and_signature_do_not_change_the_signed_bytes() {
        let a = json::parse(r#"{"b":1,"a":{"y":2,"x":[3,{"q":1,"p":2}]},"signature":"aa"}"#)
            .expect("json");
        let b =
            json::parse(r#"{ "a": {"x": [3, {"p": 2, "q": 1}], "y": 2}, "b": 1 }"#).expect("json");
        assert_eq!(canonical(&a), canonical(&b));
        assert_eq!(
            canonical(&a),
            r#"{"a":{"x":[3,{"p":2,"q":1}],"y":2},"b":1}"#
        );
        let changed = json::parse(r#"{"a":{"x":[3,{"p":2,"q":1}],"y":3},"b":1}"#).expect("json");
        assert_ne!(digest(&a), digest(&changed));
    }

    #[test]
    fn a_repeated_key_is_found_at_any_depth() {
        let repeated = json::parse(r#"{"a":[{"k":1,"k":2}]}"#).expect("json");
        assert!(has_duplicate_keys(&repeated));
        let clean = json::parse(r#"{"a":[{"k":1},{"k":2}]}"#).expect("json");
        assert!(!has_duplicate_keys(&clean));
    }
}
