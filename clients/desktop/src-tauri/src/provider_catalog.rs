//! The provider and plan list that first-run setup and Settings offer. It is
//! read from the live daemon channel (`GET /v1/setup/options`) so both the
//! desktop and the daemon agree on exactly what can connect, with no subprocess
//! or on-disk copy of the catalog.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::channel::DaemonClient;

const TIMEOUT: Duration = Duration::from_secs(5);

/// The whole setup offer read from the live daemon.
pub fn catalog(client: &DaemonClient) -> Result<Value, String> {
    let started = Instant::now();
    let value = client.get("/v1/setup/options", TIMEOUT)?;
    if !valid_catalog(&value) {
        return Err("the daemon returned an invalid setup catalog".to_string());
    }
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    crate::frame::log(&format!(
        "provider_catalog source=channel ms={elapsed_ms:.3}"
    ));
    Ok(value)
}

/// The hosted providers an API key connects, in the shape the onboarding and
/// Settings screens render.
pub fn options(client: &DaemonClient) -> Result<Value, String> {
    Ok(hosted_options(&catalog(client)?))
}

pub fn hosted_options(catalog: &Value) -> Value {
    let items = catalog
        .get("hosted")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Value::Array(
        items
            .iter()
            .map(|item| {
                let id = item.get("id").and_then(Value::as_str).unwrap_or("");
                let name = item.get("name").and_then(Value::as_str).unwrap_or(id);
                let plan = item.get("plan").and_then(Value::as_bool).unwrap_or(false);
                json!({
                    "id": id,
                    "name": name,
                    "kind": item.get("kind").cloned().unwrap_or(Value::Null),
                    "api_base": item.get("api_base").cloned().unwrap_or(Value::Null),
                    "default_model": item.get("default_model").and_then(Value::as_str).unwrap_or(""),
                    "plan": plan,
                    "note": provider_note(id, name, plan),
                })
            })
            .collect(),
    )
}

fn provider_note(id: &str, name: &str, plan: bool) -> String {
    if id == "openrouter" {
        return "One key, many models. Every OpenRouter request passes through OpenRouter's servers; direct provider keys and local models are equally supported.".to_string();
    }
    if plan {
        return format!(
            "Your {name} plan key. Hutch checks it against the plan; work counts against the plan's allowance."
        );
    }
    format!("Your own {name} key. Direct provider keys and OpenRouter are presented as equals.")
}

/// One hosted provider entry from the live catalog, or an actionable error.
pub(crate) fn hosted(client: &DaemonClient, provider_id: &str) -> Result<Value, String> {
    options(client)?
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(provider_id))
        })
        .cloned()
        .ok_or_else(|| format!("unknown provider {provider_id}"))
}

fn valid_catalog(value: &Value) -> bool {
    value.is_object()
        && value.get("hosted").is_some_and(Value::is_array)
        && value.get("subscriptions").is_some_and(Value::is_array)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_options_keep_the_daemon_list_and_add_notes() {
        let catalog = json!({
            "hosted": [
                {"id": "openrouter", "name": "OpenRouter", "kind": "openrouter", "api_base": "https://openrouter.ai/api/v1", "plan": false, "default_model": "deepseek/x"},
                {"id": "groq", "name": "Groq", "kind": "other", "api_base": "https://api.groq.com/openai/v1", "plan": false, "default_model": null},
                {"id": "opencode-go", "name": "OpenCode Go", "kind": "other", "api_base": "https://opencode.ai/inference/go/openai/v1", "plan": true, "default_model": null}
            ]
        });
        let options = hosted_options(&catalog);
        let items = options.as_array().expect("options");
        let ids: Vec<&str> = items
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(ids, ["openrouter", "groq", "opencode-go"]);
        assert_eq!(items[0]["default_model"], "deepseek/x");
        assert_eq!(items[1]["default_model"], "");
        assert!(
            items[0]["note"]
                .as_str()
                .unwrap()
                .contains("OpenRouter's servers")
        );
        assert!(items[2]["note"].as_str().unwrap().contains("plan key"));
        assert_eq!(items[2]["plan"], true);
    }

    #[test]
    fn a_missing_hosted_list_gives_no_options() {
        assert_eq!(hosted_options(&json!({})), json!([]));
    }

    #[test]
    fn an_invalid_catalog_is_refused() {
        assert!(!valid_catalog(&json!({})));
        assert!(!valid_catalog(
            &json!({"hosted": "bad", "subscriptions": []})
        ));
        assert!(valid_catalog(&json!({"hosted": [], "subscriptions": []})));
    }
}
