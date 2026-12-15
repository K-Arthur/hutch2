use std::path::{Path, PathBuf};

use crate::json::{self, Json};

use super::config::channels_dir;

pub fn state_path(app_data: &Path, channel: &str) -> PathBuf {
    channels_dir(app_data).join(format!("state-{channel}.json"))
}

pub fn load_json(app_data: &Path, channel: &str) -> Json {
    let path = state_path(app_data, channel);
    match std::fs::read_to_string(&path) {
        Ok(text) => json::parse(&text).unwrap_or_else(|error| {
            eprintln!(
                "hutch channels: cannot parse {}: {error}; starting from empty state",
                path.display()
            );
            Json::object(vec![])
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Json::object(vec![]),
        Err(error) => {
            eprintln!(
                "hutch channels: cannot read {}: {error}; starting from empty state",
                path.display()
            );
            Json::object(vec![])
        }
    }
}

pub fn save_json(app_data: &Path, channel: &str, value: &Json) -> Result<(), String> {
    let path = state_path(app_data, channel);
    crate::supervisor::paths::write_atomic(&path, &value.to_string())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
