use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};

#[derive(Clone, Debug, Default)]
pub struct DownloadState {
    pub model: Option<String>,
    pub status: String,
    pub percent: Option<u64>,
    pub message: Option<String>,
    pub size_bytes: Option<u64>,
}

pub fn detect() -> Value {
    json!({
        "ollama": detect_ollama(),
        "lmstudio": detect_lmstudio(),
    })
}

fn detect_ollama() -> Value {
    let payload = match curl_json("http://127.0.0.1:11434/api/tags") {
        Ok(payload) => payload,
        Err(reason) => return json!({ "running": false, "models": [], "reason": reason }),
    };
    let models: Vec<Value> = payload
        .get("models")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(ollama_model).collect())
        .unwrap_or_default();
    json!({ "running": true, "models": models })
}

fn ollama_model(item: &Value) -> Value {
    let id = item
        .get("name")
        .or_else(|| item.get("model"))
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let size = item.get("size").and_then(Value::as_u64);
    let details = item.get("details").cloned().unwrap_or_else(|| json!({}));
    json!({
        "id": id,
        "size_bytes": size,
        "size": size.map(human_bytes).unwrap_or_else(|| "size unknown".to_string()),
        "parameter_size": details.get("parameter_size").cloned().unwrap_or(Value::Null),
        "family": details.get("family").cloned().unwrap_or(Value::Null),
        "quantization": details.get("quantization_level").cloned().unwrap_or(Value::Null),
    })
}

fn detect_lmstudio() -> Value {
    let rich = curl_json("http://127.0.0.1:1234/api/v0/models");
    let payload = match rich {
        Ok(payload) => payload,
        Err(_) => match curl_json("http://127.0.0.1:1234/v1/models") {
            Ok(payload) => payload,
            Err(reason) => {
                return json!({ "running": false, "models": [], "reason": reason });
            }
        },
    };
    let models: Vec<Value> = payload
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let id = item.get("id").and_then(Value::as_str).unwrap_or("unknown");
                    json!({
                        "id": id,
                        "size_bytes": Value::Null,
                        "size": "size unknown until loaded",
                        "state": item.get("state").cloned().unwrap_or(Value::Null),
                        "context_length": item.get("max_context_length").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    json!({ "running": true, "models": models })
}

pub fn download_size(model: &str) -> Result<Value, String> {
    let model = model.trim();
    if !valid_model(model) {
        return Err("Use a model name such as qwen2.5:0.5b.".to_string());
    }
    let url = manifest_url(model)?;
    let payload =
        curl_json_with_accept(&url, "application/vnd.docker.distribution.manifest.v2+json")?;
    let mut size = payload
        .get("config")
        .and_then(|config| config.get("size"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if let Some(layers) = payload.get("layers").and_then(Value::as_array) {
        size += layers
            .iter()
            .filter_map(|layer| layer.get("size").and_then(Value::as_u64))
            .sum::<u64>();
    }
    if size == 0 {
        return Err("the registry did not state a size for that model".to_string());
    }
    Ok(json!({
        "model": model,
        "size_bytes": size,
        "size": human_bytes(size),
    }))
}

fn manifest_url(model: &str) -> Result<String, String> {
    let (name, tag) = match model.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => (name, tag),
        _ => (model, "latest"),
    };
    if name.is_empty() {
        return Err("the model name is empty".to_string());
    }
    let path = if name.contains('/') {
        format!("v2/{name}/manifests/{tag}")
    } else {
        format!("v2/library/{name}/manifests/{tag}")
    };
    Ok(format!("https://registry.ollama.ai/{path}"))
}

pub fn start_download(state: Arc<Mutex<DownloadState>>, model: String) {
    let model = model.trim().to_string();
    if !valid_model(&model) {
        set_state(
            &state,
            DownloadState {
                model: Some(model),
                status: "failed".to_string(),
                message: Some("Use a model name such as qwen2.5:0.5b.".to_string()),
                ..DownloadState::default()
            },
        );
        return;
    }
    set_state(
        &state,
        DownloadState {
            model: Some(model.clone()),
            status: "downloading".to_string(),
            message: Some("Starting the download.".to_string()),
            ..DownloadState::default()
        },
    );
    thread::spawn(move || run_pull(&state, &model));
}

fn run_pull(state: &Arc<Mutex<DownloadState>>, model: &str) {
    let mut child = match Command::new("ollama")
        .args(["pull", model])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            mark_failed(state, format!("ollama is not available: {error}"));
            return;
        }
    };
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            update_progress(state, &line, model);
        }
    }
    match child.wait() {
        Ok(status) if status.success() => {
            let mut current = state.lock().unwrap_or_else(|error| error.into_inner());
            current.status = "downloaded".to_string();
            current.percent = Some(100);
            current.message = Some("The model is ready to use.".to_string());
        }
        Ok(status) => mark_failed(
            state,
            format!("ollama pull exited with {}", status.code().unwrap_or(-1)),
        ),
        Err(error) => mark_failed(state, format!("ollama pull did not finish: {error}")),
    }
}

fn update_progress(state: &Arc<Mutex<DownloadState>>, line: &str, model: &str) {
    let mut current = state.lock().unwrap_or_else(|error| error.into_inner());
    current.model = Some(model.to_string());
    current.status = "downloading".to_string();
    current.message = Some(line.trim().chars().take(200).collect());
    if let Some(percent) = percent_from(line) {
        current.percent = Some(percent);
    }
}

fn percent_from(line: &str) -> Option<u64> {
    let index = line.find('%')?;
    let prefix = &line[..index];
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let value: f64 = digits.chars().rev().collect::<String>().parse().ok()?;
    Some(value.clamp(0.0, 100.0).round() as u64)
}

fn mark_failed(state: &Arc<Mutex<DownloadState>>, message: String) {
    let mut current = state.lock().unwrap_or_else(|error| error.into_inner());
    current.status = "failed".to_string();
    current.message = Some(message);
}

fn set_state(state: &Arc<Mutex<DownloadState>>, value: DownloadState) {
    if let Ok(mut current) = state.lock() {
        *current = value;
    }
}

pub fn snapshot(state: &Arc<Mutex<DownloadState>>) -> Value {
    let current = state
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    json!({
        "model": current.model,
        "status": current.status,
        "percent": current.percent,
        "message": current.message,
        "size_bytes": current.size_bytes,
    })
}

fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 200
        && model
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._:/-".contains(character))
}

fn curl_json(url: &str) -> Result<Value, String> {
    curl_json_with_accept(url, "application/json")
}

fn curl_json_with_accept(url: &str, accept: &str) -> Result<Value, String> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "15",
            "-H",
            &format!("Accept: {accept}"),
            url,
        ])
        .output()
        .map_err(|error| format!("curl is not available: {error}"))?;
    if !output.status.success() {
        return Err(format!("the address {url} did not answer"));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("the address {url} returned invalid JSON: {error}"))
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ollama_progress_percentages() {
        assert_eq!(percent_from("pulling 4f2a:  42% ▕████      ▏"), Some(42));
        assert_eq!(percent_from("verifying sha256 digest"), None);
    }

    #[test]
    fn rejects_a_model_name_with_shell_metacharacters() {
        assert!(!valid_model("qwen2.5:0.5b; rm -rf /"));
        assert!(valid_model("qwen2.5:0.5b"));
    }

    #[test]
    fn states_sizes_in_plain_units() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1_500_000), "1.5 MB");
    }
}
