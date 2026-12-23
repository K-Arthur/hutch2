use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::json::{self, Json};

use super::pin::{Pin, PinError};
use super::{SupervisorError, paths};
use crate::time::now_rfc3339;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledRecord {
    pub active: Pin,
    pub previous: Option<Pin>,
    pub active_path: PathBuf,
    pub previous_path: Option<PathBuf>,
    pub installed_at: String,
    pub version_output: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UpdateReceipt {
    pub active: Pin,
    pub previous: Option<Pin>,
    pub rolled_back: bool,
    pub reason: Option<String>,
    pub ready_latency_ms: Option<u64>,
    pub follow_up: String,
}

pub fn install_binary(
    app_data: &Path,
    source: &Path,
    pin: &Pin,
) -> Result<InstalledRecord, SupervisorError> {
    pin.verify(source).map_err(map_pin_error)?;
    paths::ensure_dirs(app_data).map_err(|error| SupervisorError::Io {
        context: "create app-data directories".to_string(),
        source: error,
    })?;
    let destination = pin.binary_path(app_data);
    let temporary = destination.with_extension(format!("tmp-{}", std::process::id()));
    fs::copy(source, &temporary).map_err(|error| SupervisorError::Io {
        context: format!("copy {} to {}", source.display(), temporary.display()),
        source: error,
    })?;
    pin.verify(&temporary).map_err(map_pin_error)?;
    make_executable(&temporary);
    fs::rename(&temporary, &destination).map_err(|error| SupervisorError::Io {
        context: format!("install {}", destination.display()),
        source: error,
    })?;
    let cache = super::pin_cache::cache_path(&paths::binaries_dir(app_data), &destination);
    pin.remember(&destination, &cache);

    let existing = read_installed(app_data)?;
    let (previous, previous_path) = match existing {
        Some(record) if record.active != *pin => (Some(record.active), Some(record.active_path)),
        Some(record) => (record.previous, record.previous_path),
        None => (None, None),
    };
    let record = InstalledRecord {
        active: pin.clone(),
        previous,
        active_path: destination.clone(),
        previous_path,
        installed_at: now_rfc3339(),
        version_output: probe_version(&destination),
    };
    write_installed(app_data, &record)?;
    Ok(record)
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | 0o755);
        let _ = fs::set_permissions(path, permissions);
    }
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) {}

fn probe_version(path: &Path) -> Option<String> {
    let output = Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.lines().next()?.trim();
    if first.is_empty() {
        return None;
    }
    Some(first.chars().take(200).collect())
}

pub fn read_installed(app_data: &Path) -> Result<Option<InstalledRecord>, SupervisorError> {
    let path = paths::installed_path(app_data);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(SupervisorError::Io {
                context: format!("read {}", path.display()),
                source: error,
            });
        }
    };
    let value = json::parse(&text)
        .map_err(|error| SupervisorError::State(format!("installed record: {error}")))?;
    InstalledRecord::from_json(&value).map(Some)
}

pub fn installed_record(app_data: &Path) -> Result<Option<InstalledRecord>, SupervisorError> {
    read_installed(app_data)
}

pub fn write_installed(app_data: &Path, record: &InstalledRecord) -> Result<(), SupervisorError> {
    let text = record.to_json().to_string();
    paths::write_atomic(&paths::installed_path(app_data), &text).map_err(|error| {
        SupervisorError::Io {
            context: "write installed record".to_string(),
            source: error,
        }
    })
}

impl InstalledRecord {
    pub(crate) fn to_json(&self) -> Json {
        Json::object(vec![
            ("active", self.active.to_json()),
            (
                "previous",
                option_json(self.previous.as_ref(), Pin::to_json),
            ),
            (
                "active_path",
                Json::string(self.active_path.to_string_lossy()),
            ),
            (
                "previous_path",
                Json::from(
                    self.previous_path
                        .as_ref()
                        .map(|path| path.to_string_lossy().to_string()),
                ),
            ),
            ("installed_at", Json::string(&self.installed_at)),
            ("version_output", Json::from(self.version_output.clone())),
        ])
    }

    pub(crate) fn from_json(value: &Json) -> Result<Self, SupervisorError> {
        let active = value
            .get("active")
            .ok_or_else(|| SupervisorError::State("installed record has no active pin".into()))
            .and_then(|pin| {
                Pin::from_json(pin).map_err(|error| SupervisorError::State(error.to_string()))
            })?;
        let previous = match value.get("previous") {
            Some(Json::Null) | None => None,
            Some(pin) => Some(
                Pin::from_json(pin).map_err(|error| SupervisorError::State(error.to_string()))?,
            ),
        };
        let active_path = required_path(value, "active_path")?;
        let previous_path = optional_path(value, "previous_path")?;
        let installed_at = value
            .get("installed_at")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string();
        let version_output = value
            .get("version_output")
            .and_then(Json::as_str)
            .map(str::to_string);
        Ok(Self {
            active,
            previous,
            active_path,
            previous_path,
            installed_at,
            version_output,
        })
    }
}

fn option_json<T>(value: Option<&T>, encode: fn(&T) -> Json) -> Json {
    match value {
        Some(value) => encode(value),
        None => Json::Null,
    }
}

fn required_path(value: &Json, key: &str) -> Result<PathBuf, SupervisorError> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| SupervisorError::State(format!("installed record has no {key}")))
}

fn optional_path(value: &Json, key: &str) -> Result<Option<PathBuf>, SupervisorError> {
    match value.get(key) {
        Some(Json::Null) | None => Ok(None),
        Some(Json::String(path)) => Ok(Some(PathBuf::from(path))),
        Some(_) => Err(SupervisorError::State(format!(
            "installed record has an invalid {key}"
        ))),
    }
}

fn map_pin_error(error: PinError) -> SupervisorError {
    match error {
        PinError::Missing(path) => SupervisorError::MissingBinary { path },
        PinError::SizeMismatch {
            path,
            expected,
            actual,
        } => SupervisorError::SizeMismatch {
            path,
            expected,
            actual,
        },
        PinError::HashMismatch {
            path,
            expected,
            actual,
        } => SupervisorError::HashMismatch {
            path,
            expected,
            actual,
        },
        other => SupervisorError::Install(other.to_string()),
    }
}

pub fn follow_up_note() -> String {
    "Re-verify ZeroClaw ACP session/cancel behaviour (S0.2) as part of the upgrade ritual."
        .to_string()
}
