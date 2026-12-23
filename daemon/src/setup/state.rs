use std::path::{Path, PathBuf};

use crate::bots;
use crate::bots::config::MAIN_BOT_ID;
use crate::json::{self, Json};
use crate::provider::SystemCredentials;
use crate::provider::credentials::CredentialStore;
use crate::provider::types::AuthMethod;
use crate::provider::{load_provider_file, load_router_config, provider_path, router_path};
use crate::supervisor::paths;

use super::SetupError;
use super::catalog;

pub fn marker_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("onboarding.json")
}

pub fn load_marker(app_data: &Path) -> Json {
    std::fs::read_to_string(marker_path(app_data))
        .ok()
        .and_then(|text| json::parse(&text).ok())
        .filter(|value| value.as_object().is_some())
        .unwrap_or_else(|| Json::Object(Vec::new()))
}

pub fn update_marker(app_data: &Path, patch: Vec<(&str, Json)>) -> Result<Json, SetupError> {
    let mut marker = load_marker(app_data);
    let Json::Object(entries) = &mut marker else {
        return Err(SetupError::unavailable(
            "setup_marker_unavailable",
            "the shared setup marker is not an object",
        ));
    };
    for (key, value) in patch {
        set_entry(entries, key, value);
    }
    let path = marker_path(app_data);
    let text = format!("{marker}\n");
    paths::write_atomic(&path, &text).map_err(|error| {
        SetupError::unavailable(
            "setup_marker_unavailable",
            format!("cannot write {}: {error}", path.display()),
        )
    })?;
    Ok(marker)
}

pub fn marker_string(marker: &Json, key: &str) -> Option<String> {
    marker
        .get(key)
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
}

pub fn set_entry(entries: &mut Vec<(String, Json)>, key: &str, value: Json) {
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

pub fn now_unix() -> u64 {
    u64::try_from(crate::time::unix_millis() / 1000).unwrap_or(u64::MAX)
}

pub fn policy_workspace(app_data: &Path) -> Option<String> {
    let text = std::fs::read_to_string(app_data.join("policy").join("policy.json")).ok()?;
    let value = json::parse(&text).ok()?;
    value
        .get("workspace")
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub fn setup_state(app_data: &Path) -> Result<Json, SetupError> {
    let marker = load_marker(app_data);
    let provider = provider_view(app_data, &marker)?;
    let connected = provider
        .get("connected")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let workspace = policy_workspace(app_data);
    let workspace_exists = workspace
        .as_deref()
        .and_then(|path| std::fs::canonicalize(path).ok())
        .map(|path| path.is_dir())
        .unwrap_or(false);
    let default_path = catalog::default_workspace();
    let bot = bots::get_view(app_data, MAIN_BOT_ID)
        .map_err(|error| SetupError::unavailable("bot_config_unavailable", error.message))?;
    let bot_configured = bot
        .get("configured")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let complete = connected && workspace.is_some() && bot_configured;
    Ok(Json::object(vec![
        ("setup_complete", Json::from(complete)),
        ("provider", provider),
        (
            "workspace",
            Json::object(vec![
                ("path", Json::from(workspace)),
                ("exists", Json::from(workspace_exists)),
            ]),
        ),
        (
            "default_workspace",
            Json::object(vec![
                ("path", Json::string(default_path.display().to_string())),
                ("exists", Json::from(default_path.is_dir())),
            ]),
        ),
        ("bot", bot),
    ]))
}

fn provider_view(app_data: &Path, marker: &Json) -> Result<Json, SetupError> {
    let (provider_id, model_id) = router_selection(app_data)?;
    let record = selected_record(app_data, &provider_id)?;
    let local = record
        .as_ref()
        .map(|record| record.provider.kind.is_local())
        .unwrap_or(false);
    let key_ref = record
        .as_ref()
        .map(|record| record.provider.auth.credential_ref.clone());
    let key_present = record.as_ref().map(|record| {
        if record.provider.auth.method == AuthMethod::None || local {
            true
        } else {
            SystemCredentials::for_app_data(app_data)
                .provider_key_present(&record.provider.auth.credential_ref)
                .unwrap_or(false)
        }
    });
    let declared = match (&record, &model_id) {
        (Some(record), Some(model)) => record.model(model).is_some(),
        _ => false,
    };
    let marker_provider = marker_string(marker, "provider");
    let marker_matches = match (&provider_id, &marker_provider) {
        (Some(selected), Some(recorded)) => selected == recorded,
        _ => false,
    };
    let test_run_id = if marker_matches {
        marker_string(marker, "test_run_id")
    } else {
        None
    };
    let connected = record.is_some()
        && declared
        && key_present.unwrap_or(false)
        && marker_matches
        && test_run_id.is_some();
    let kind = record
        .as_ref()
        .map(|record| record.provider.kind.as_str().to_string());
    let connected_at = if marker_matches {
        marker.get("connected_at").cloned()
    } else {
        None
    };
    Ok(provider_value(
        connected,
        provider_id,
        model_id,
        kind,
        local,
        key_ref,
        key_present,
        connected_at,
        test_run_id,
    ))
}

#[allow(clippy::too_many_arguments)]
fn provider_value(
    connected: bool,
    provider_id: Option<String>,
    model_id: Option<String>,
    kind: Option<String>,
    local: bool,
    key_ref: Option<String>,
    key_present: Option<bool>,
    connected_at: Option<Json>,
    test_run_id: Option<String>,
) -> Json {
    Json::object(vec![
        ("connected", Json::from(connected)),
        ("provider", Json::from(provider_id)),
        ("model", Json::from(model_id)),
        ("kind", Json::from(kind)),
        ("local", Json::from(local)),
        ("key_ref", Json::from(key_ref)),
        ("key_present", Json::from(key_present)),
        ("connected_at", Json::from(connected_at)),
        ("test_run_id", Json::from(test_run_id)),
    ])
}

fn selected_record(
    app_data: &Path,
    provider_id: &Option<String>,
) -> Result<Option<crate::provider::ProviderRecord>, SetupError> {
    let Some(id) = provider_id else {
        return Ok(None);
    };
    if !provider_path(app_data, id).exists() {
        return Ok(None);
    }
    let record = load_provider_file(&provider_path(app_data, id))
        .map_err(|error| SetupError::unavailable("provider_config_unavailable", error))?;
    Ok(Some(record))
}

fn router_selection(app_data: &Path) -> Result<(Option<String>, Option<String>), SetupError> {
    if !router_path(app_data).exists() {
        return Ok((None, None));
    }
    let router = load_router_config(app_data)
        .map_err(|error| SetupError::unavailable("provider_config_unavailable", error))?;
    let Some(choice) = router.bots.get(MAIN_BOT_ID) else {
        return Ok((None, None));
    };
    Ok((choice.provider.clone(), choice.model.clone()))
}
