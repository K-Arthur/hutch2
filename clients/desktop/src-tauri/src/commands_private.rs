use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};

use crate::AppState;
use crate::channel::DaemonClient;
use crate::commands_run::client_wait;
use crate::{preferences, setup};

fn client_opt(state: &AppState) -> Option<DaemonClient> {
    state.channel.lock().ok().and_then(|slot| slot.clone())
}

#[tauri::command]
pub fn private_model_check(
    bot_id: Option<String>,
    model: Option<String>,
    provider: Option<String>,
    state: State<'_, AppState>,
) -> Value {
    let bot = bot_id.as_deref().unwrap_or("default");
    if let Some(client) = client_opt(&state) {
        let mut query = format!("bot_id={}", url_encode(bot));
        if let Some(m) = model.as_deref().filter(|s| !s.trim().is_empty()) {
            query.push_str(&format!("&model={}", url_encode(m.trim())));
        }
        if let Some(p) = provider.as_deref().filter(|s| !s.trim().is_empty()) {
            query.push_str(&format!("&provider={}", url_encode(p.trim())));
        }
        if let Ok(value) = client.get(
            &format!("/v1/private/model?{query}"),
            Duration::from_secs(3),
        ) {
            return value;
        }
    }
    fallback_model_info(&state.app_data, model.as_deref(), provider.as_deref())
}

fn fallback_model_info(app_data: &Path, model: Option<&str>, provider: Option<&str>) -> Value {
    let engine = setup::selected_engine(app_data).unwrap_or_else(|| json!({}));
    let pid = provider
        .filter(|s| !s.trim().is_empty())
        .or_else(|| engine.get("provider").and_then(Value::as_str))
        .unwrap_or("unconfigured");
    let mid = model
        .filter(|s| !s.trim().is_empty())
        .or_else(|| engine.get("model").and_then(Value::as_str))
        .unwrap_or("");
    let pname = provider_display_name(app_data, pid);
    let local = matches!(pid, "ollama" | "lmstudio" | "local");
    let warning = if local || pid == "unconfigured" {
        Value::Null
    } else {
        json!(format!(
            "Private from Hutch: nothing is saved, no memory is read or written, and this chat never reaches your phone. But what you send goes to {pname} to be answered, so it is not private from {pname}. Only a model on this computer is fully private."
        ))
    };
    json!({
        "provider_id": pid,
        "provider_name": pname,
        "model": mid,
        "local": local,
        "warning": warning,
    })
}

fn provider_display_name(app_data: &Path, provider_id: &str) -> String {
    let path = setup::providers_dir(app_data).join(format!("{provider_id}.json"));
    if let Ok(text) = fs::read_to_string(&path)
        && let Ok(val) = serde_json::from_str::<Value>(&text)
        && let Some(name) = val
            .pointer("/provider/display_name")
            .and_then(Value::as_str)
    {
        return name.to_string();
    }
    match provider_id {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "openrouter" => "OpenRouter",
        "google" | "gemini" => "Google",
        "ollama" => "Ollama (this computer)",
        "lmstudio" => "LM Studio (this computer)",
        other => other,
    }
    .to_string()
}

#[tauri::command]
pub fn create_private_run(
    assistant_id: String,
    prompt: String,
    model_override: Option<String>,
    provider: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))?;
    let mut body = json!({
        "prompt": prompt,
        "bot_id": assistant_id,
        "private": true,
    });
    if let Some(map) = body.as_object_mut() {
        if let Some(m) = model_override.filter(|s| !s.trim().is_empty()) {
            map.insert("model_override".to_string(), json!(m));
        }
        if let Some(p) = provider.filter(|s| !s.trim().is_empty()) {
            map.insert("provider".to_string(), json!(p));
        }
    }
    let result = client.post("/v1/runs", Some(&body), Duration::from_secs(10));
    if result.is_ok() {
        state.presence_wake.notify();
    }
    result
}

#[tauri::command]
pub fn window_close_or_hide(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let keep_running = preferences::load_preferences(&state.app_data)
        .map(|prefs| prefs.general.keep_running_on_close)
        .unwrap_or(true);
    if keep_running {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
        return Ok(json!({ "action": "hidden" }));
    }
    crate::commands_run::shutdown(&state);
    app.exit(0);
    Ok(json!({ "action": "exited" }))
}

#[tauri::command]
pub fn app_quit_now(app: AppHandle, state: State<'_, AppState>) -> Value {
    crate::commands_run::shutdown(&state);
    app.exit(0);
    json!({ "quit": true })
}

fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
