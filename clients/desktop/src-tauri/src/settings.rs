use std::path::Path;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::{keychain, settings_export, settings_memory, settings_providers, setup};

pub fn view(app_data: &Path, client: Option<&DaemonClient>) -> Result<Value, String> {
    let (providers, catalog_error) = settings_providers::list(client, app_data);
    Ok(json!({
        "providers": providers,
        "catalog_error": catalog_error,
        "memory": settings_memory::view(app_data)?,
        "data_location": data_location(app_data),
        "keychain_service": keychain::service(),
        "export_root": settings_export::default_root().to_string_lossy(),
        "delete_confirmation": crate::settings_delete::CONFIRMATION,
    }))
}

pub fn data_location(app_data: &Path) -> Value {
    let entries = vec![
        entry("app_data", "Hutch app data", app_data),
        entry("transcript", "Transcripts", &app_data.join("transcript")),
        entry("memory", "Memory", &app_data.join("memory")),
        entry("bots", "Assistant configuration", &app_data.join("bots")),
        entry("policy", "Policy and workspace", &app_data.join("policy")),
        entry(
            "providers",
            "Provider configuration",
            &app_data.join("providers"),
        ),
        entry("desktop", "App settings", &app_data.join("desktop")),
        entry("state", "Engine state", &app_data.join("state")),
        entry("logs", "Logs", &app_data.join("logs")),
        entry("zeroclaw", "Engine data", &app_data.join("zeroclaw")),
    ];
    json!({
        "app_data": app_data.to_string_lossy(),
        "exists": app_data.exists(),
        "workspace": setup::read_workspace(app_data),
        "entries": entries,
    })
}

fn entry(key: &str, label: &str, path: &Path) -> Value {
    json!({
        "key": key,
        "label": label,
        "path": path.to_string_lossy(),
        "exists": path.exists(),
    })
}
