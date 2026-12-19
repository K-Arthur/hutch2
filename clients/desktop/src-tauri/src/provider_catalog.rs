//! The provider and plan list that first-run setup and Settings offer. It is
//! read from the daemon (`hutch-daemon setup options`) so both clients list
//! exactly what the daemon can connect.
//!
//! The option list is static for one daemon binary, so a successful CLI read is
//! cached in memory and under `desktop/provider-catalog.json` beside the app
//! data, keyed by the daemon binary's path, size and modification time. A warm
//! open reads the cache instead of spawning the CLI subprocess again; a new
//! daemon binary invalidates the key and the next cold read runs the CLI once.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::provider_setup::{run_cli, short};

const CACHE_FILE: &str = "desktop/provider-catalog.json";

struct Cached {
    key: String,
    options: Value,
}

static MEMORY: Mutex<Option<Cached>> = Mutex::new(None);

/// The whole setup list: hosted providers, local servers and plans. Reads the
/// session-static catalog from memory or the on-disk cache before spawning the
/// daemon CLI.
pub fn catalog(app_data: &Path) -> Result<Value, String> {
    let key = binary_key();
    let mut memory = MEMORY
        .lock()
        .map_err(|error| format!("the provider catalog cache is unavailable: {error}"))?;
    if let Some(cached) = memory.as_ref()
        && cached.key == key
    {
        crate::frame::log("provider_catalog source=memory");
        return Ok(cached.options.clone());
    }
    let path = cache_path(app_data);
    if let Some(options) = read_cache(&path, &key) {
        crate::frame::log("provider_catalog source=disk ms=0.000");
        *memory = Some(Cached {
            key,
            options: options.clone(),
        });
        return Ok(options);
    }
    let started = Instant::now();
    let (stdout, stderr) = run_cli(&["setup".to_string(), "options".to_string()])?;
    let options: Value = serde_json::from_str(&stdout).map_err(|error| {
        format!(
            "the setup options call returned no usable list: {error}; {}",
            short(&stderr)
        )
    })?;
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    crate::frame::log(&format!("provider_catalog source=spawn ms={elapsed_ms:.3}"));
    write_cache(&path, &key, &options);
    *memory = Some(Cached {
        key,
        options: options.clone(),
    });
    Ok(options)
}

/// The hosted providers an API key connects, in the shape the onboarding and
/// Settings screens render.
pub fn options(app_data: &Path) -> Result<Value, String> {
    Ok(hosted_options(&catalog(app_data)?))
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

pub(crate) fn hosted(app_data: &Path, provider_id: &str) -> Result<Value, String> {
    options(app_data)?
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(provider_id))
        })
        .cloned()
        .ok_or_else(|| format!("unknown provider {provider_id}"))
}

fn binary_key() -> String {
    let path = crate::daemon_service::find_binary();
    match fs::metadata(&path) {
        Ok(meta) => {
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis())
                .unwrap_or(0);
            format!("{}:{}:{}", path.display(), meta.len(), modified)
        }
        Err(_) => format!("{}:missing", path.display()),
    }
}

fn cache_path(app_data: &Path) -> PathBuf {
    app_data.join(CACHE_FILE)
}

fn valid_catalog(value: &Value) -> bool {
    value.is_object()
        && value.get("hosted").is_some_and(Value::is_array)
        && value.get("subscriptions").is_some_and(Value::is_array)
}

fn read_cache(path: &Path, key: &str) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    let document: Value = serde_json::from_str(&text).ok()?;
    if document.get("binary").and_then(Value::as_str) != Some(key) {
        return None;
    }
    document
        .get("options")
        .filter(|value| valid_catalog(value))
        .cloned()
}

fn write_cache(path: &Path, key: &str, options: &Value) {
    let document = json!({ "binary": key, "options": options });
    if let Err(error) = crate::setup::write_atomic(path, &(document.to_string() + "\n")) {
        crate::frame::log(&format!(
            "provider_catalog cache_write_error={}",
            error.replace('\n', " ")
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hutch-provider-catalog-{name}-{}-{}",
            std::process::id(),
            crate::setup::now_unix()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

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
    fn cache_round_trips_only_for_the_same_binary_key() {
        let dir = scratch("roundtrip");
        let path = cache_path(&dir);
        let value = json!({"hosted": [{"id": "openrouter"}], "subscriptions": []});
        write_cache(&path, "daemon:12:34", &value);
        assert_eq!(read_cache(&path, "daemon:12:34"), Some(value));
        assert_eq!(read_cache(&path, "daemon:12:35"), None);
        assert_eq!(read_cache(&path, "other:12:34"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_cache_file_is_ignored() {
        let dir = scratch("damaged");
        let path = cache_path(&dir);
        fs::create_dir_all(path.parent().expect("parent")).expect("cache dir");
        fs::write(&path, "{not json").expect("write");
        assert_eq!(read_cache(&path, "daemon"), None);
        fs::write(&path, "{\"binary\":\"daemon\",\"options\":[]}").expect("write");
        assert_eq!(read_cache(&path, "daemon"), None);
        fs::write(
            &path,
            "{\"binary\":\"daemon\",\"options\":{\"hosted\":\"bad\",\"subscriptions\":[]}}",
        )
        .expect("write");
        assert_eq!(read_cache(&path, "daemon"), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
