use serde_json::Value;

const REQUIRED_GROUPS: [&str; 6] = [
    "totals",
    "runs",
    "days",
    "bots",
    "providers",
    "action_classes",
];

/// Validate a `GET /v1/spend` response before the desktop renders it.
///
/// The route is the source of truth for totals, days, bots, providers, action
/// classes and the public-run list. A non-object, an unavailable response, or
/// a response missing a group returns an error so the surface shows its
/// unavailable state instead of partial figures.
pub fn from_route(route: Value) -> Result<Value, String> {
    let object = route
        .as_object()
        .ok_or_else(|| "the daemon returned a non-object spend view".to_string())?;
    if object.get("available").and_then(Value::as_bool) != Some(true) {
        return Err("the spend route did not report available spend".to_string());
    }
    for key in REQUIRED_GROUPS {
        if !object.contains_key(key) {
            return Err(format!("the spend route response is missing {key}"));
        }
    }
    if !object.get("totals").is_some_and(Value::is_object)
        || !object.get("action_classes").is_some_and(Value::is_object)
        || ["runs", "days", "bots", "providers"]
            .iter()
            .any(|key| !object.get(*key).is_some_and(Value::is_array))
    {
        return Err("the spend route response has an invalid group shape".to_string());
    }
    Ok(route)
}

#[cfg(test)]
#[path = "spend_tests.rs"]
mod tests;
