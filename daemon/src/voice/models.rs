//! Daemon view of the pinned voice model catalog (`voice/models.lock.json`)
//! and model install job plumbing. Downloads/extraction run in the explicitly
//! spawned `hutch-voice --install-model` process, never in the daemon binary.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::json::{self, Json};

const CATALOG_JSON: &str = include_str!("../../../voice/models.lock.json");

#[derive(Debug, Clone, PartialEq)]
pub struct ModelEntry {
    pub id: String,
    pub kind: String,
    pub engine: String,
    pub revision: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
}

pub fn catalog() -> Vec<ModelEntry> {
    let Ok(value) = json::parse(CATALOG_JSON) else {
        return Vec::new();
    };
    let Some(items) = value.get("models").and_then(Json::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            Some(ModelEntry {
                id: text(item, "id")?,
                kind: text(item, "kind")?,
                engine: text(item, "engine")?,
                revision: text(item, "revision").unwrap_or_default(),
                url: text(item, "url")?,
                sha256: text(item, "sha256")?,
                bytes: item.get("bytes").and_then(Json::as_u64).unwrap_or(0),
                license: text(item, "license")?,
            })
        })
        .collect()
}

pub fn find_model(id: &str) -> Option<ModelEntry> {
    catalog().into_iter().find(|entry| entry.id == id)
}

pub fn installed_path(app_data: &Path, entry: &ModelEntry) -> PathBuf {
    app_data
        .join("voice")
        .join("models")
        .join(&entry.engine)
        .join(&entry.id)
        .join("installed.json")
}

pub fn is_installed(app_data: &Path, entry: &ModelEntry) -> bool {
    installed_path(app_data, entry).is_file()
}

pub fn status_json(app_data: &Path, jobs: &[(String, Json)]) -> Json {
    let models: Vec<Json> = catalog()
        .into_iter()
        .map(|entry| {
            let installed = is_installed(app_data, &entry);
            let job = jobs
                .iter()
                .find(|(id, _)| id == &entry.id)
                .map(|(_, job)| job.clone())
                .unwrap_or(Json::Null);
            Json::object(vec![
                ("id", Json::string(&entry.id)),
                ("kind", Json::string(&entry.kind)),
                ("engine", Json::string(&entry.engine)),
                ("revision", Json::string(&entry.revision)),
                ("installed", Json::from(installed)),
                ("bytes", Json::from(entry.bytes)),
                ("license", Json::string(&entry.license)),
                ("sha256", Json::string(&entry.sha256)),
                ("url", Json::string(&entry.url)),
                ("install", job),
            ])
        })
        .collect();
    Json::Array(models)
}

pub fn spawn_install(
    binary: &Path,
    app_data: &Path,
    entry: &ModelEntry,
    source: Option<&Path>,
) -> Result<Child, String> {
    let mut command = Command::new(binary);
    command
        .arg("--install-model")
        .arg(&entry.id)
        .arg("--app-data")
        .arg(app_data)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(source) = source {
        command.arg("--source").arg(source);
    }
    command
        .spawn()
        .map_err(|error| format!("cannot spawn voice model installer: {error}"))
}

pub fn parse_progress(line: &str) -> Option<(String, String, u64, u64, Option<String>)> {
    let value = json::parse(line).ok()?;
    let model_id = text(&value, "model_id")?;
    let phase = text(&value, "phase")?;
    let done = value.get("bytes_done").and_then(Json::as_u64).unwrap_or(0);
    let total = value.get("bytes_total").and_then(Json::as_u64).unwrap_or(0);
    Some((model_id, phase, done, total, text(&value, "message")))
}

pub fn remove_model(app_data: &Path, id: &str) -> Result<(), String> {
    let entry = find_model(id).ok_or_else(|| "unknown model id".to_string())?;
    let dir = app_data
        .join("voice")
        .join("models")
        .join(&entry.engine)
        .join(&entry.id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn text(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_parses_pinned_entries() {
        let entries = catalog();
        assert!(entries.len() >= 2);
        for entry in &entries {
            assert_eq!(entry.sha256.len(), 64);
            assert!(entry.bytes > 0);
            assert!(entry.url.starts_with("https://"));
        }
        assert!(find_model("tts-kokoro-int8-multi-lang-v1_1").is_some());
        assert!(find_model("missing").is_none());
    }

    #[test]
    fn progress_line_parses_and_ignores_other_lines() {
        let parsed = parse_progress(
            r#"{"model_id":"m1","phase":"downloading","bytes_done":10,"bytes_total":100}"#,
        )
        .expect("progress");
        assert_eq!(parsed.0, "m1");
        assert_eq!(parsed.1, "downloading");
        assert_eq!(parsed.2, 10);
        assert!(parse_progress(r#"{"event":"model_installed"}"#).is_none());
        assert!(parse_progress("noise").is_none());
    }
}
