//! The provider and plan list that first-run setup and Settings offer. It is
//! read from the daemon (`hutch-daemon setup options`) so both clients list
//! exactly what the daemon can connect.

use serde_json::{Value, json};

use crate::provider_setup::{run_cli, short};

/// The whole setup list: hosted providers, local servers and plans.
pub fn catalog() -> Result<Value, String> {
    let (stdout, stderr) = run_cli(&["setup".to_string(), "options".to_string()])?;
    serde_json::from_str(&stdout).map_err(|error| {
        format!(
            "the setup options call returned no usable list: {error}; {}",
            short(&stderr)
        )
    })
}

/// The hosted providers an API key connects, in the shape the onboarding and
/// Settings screens render.
pub fn options() -> Result<Value, String> {
    Ok(hosted_options(&catalog()?))
}

pub(crate) fn hosted_options(catalog: &Value) -> Value {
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

pub(crate) fn hosted(provider_id: &str) -> Result<Value, String> {
    options()?
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(provider_id))
        })
        .cloned()
        .ok_or_else(|| format!("unknown provider {provider_id}"))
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
}
