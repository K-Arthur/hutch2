use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub batch_low_risk: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            batch_low_risk: true,
        }
    }
}

pub fn path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("approvals-settings.json")
}

pub fn load(app_data: &Path) -> Result<Settings, String> {
    let path = path(app_data);
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Settings>(&text)
            .map_err(|error| format!("read {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

pub fn save(app_data: &Path, settings: Settings) -> Result<Value, String> {
    let path = path(app_data);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let body = serde_json::to_string_pretty(&settings)
        .map_err(|error| format!("encode approval settings: {error}"))?;
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&temporary, format!("{body}\n"))
        .map_err(|error| format!("write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, &path)
        .map_err(|error| format!("replace {}: {error}", path.display()))?;
    Ok(to_json(&settings, &path))
}

pub fn to_json(settings: &Settings, path: &Path) -> Value {
    json!({
        "batch_low_risk": settings.batch_low_risk,
        "path": path.to_string_lossy(),
    })
}
