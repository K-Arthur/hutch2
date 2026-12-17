//! The Android device-token registry (`<app-data>/push/devices.json`).
//!
//! Tokens are push addresses and are treated as sensitive: they are never
//! returned by the channel routes or written to logs, and the registry file is
//! created 0600 on Unix. A malformed registry fails closed instead of being
//! overwritten.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::json::Json;
use crate::time::now_rfc3339;

use super::registry_file::{device_id, load, persist, validate_platform, validate_token};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceError {
    InvalidToken(String),
    UnsupportedPlatform(String),
    Unavailable(String),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToken(message)
            | Self::UnsupportedPlatform(message)
            | Self::Unavailable(message) => formatter.write_str(message),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub platform: String,
    pub token: String,
    pub registered_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub id: String,
    pub platform: String,
    pub registered_at: String,
}

impl DeviceView {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("platform", Json::string(&self.platform)),
            ("registered_at", Json::string(&self.registered_at)),
        ])
    }
}

struct RegistryState {
    devices: Vec<Device>,
    load_error: Option<String>,
}

pub struct DeviceRegistry {
    path: PathBuf,
    state: Mutex<RegistryState>,
}

impl DeviceRegistry {
    pub fn open(app_data: &Path) -> Self {
        let path = app_data.join("push").join("devices.json");
        let (devices, load_error) = match load(&path) {
            Ok(devices) => (devices, None),
            Err(message) => (Vec::new(), Some(message)),
        };
        Self {
            path,
            state: Mutex::new(RegistryState {
                devices,
                load_error,
            }),
        }
    }

    pub fn register(&self, platform: &str, token: &str) -> Result<DeviceView, DeviceError> {
        validate_platform(platform)?;
        validate_token(token)?;
        let mut state = self.lock()?;
        ensure_loaded(&state)?;
        let now = now_rfc3339();
        let id = device_id(token);
        let mut devices = state.devices.clone();
        if let Some(existing) = devices.iter_mut().find(|device| device.id == id) {
            existing.registered_at = now.clone();
        } else {
            devices.push(Device {
                id: id.clone(),
                platform: platform.to_string(),
                token: token.to_string(),
                registered_at: now.clone(),
            });
        }
        persist(&self.path, &devices).map_err(DeviceError::Unavailable)?;
        state.devices = devices;
        Ok(DeviceView {
            id,
            platform: platform.to_string(),
            registered_at: now,
        })
    }

    pub fn list(&self) -> Result<Vec<DeviceView>, DeviceError> {
        let state = self.lock()?;
        ensure_loaded(&state)?;
        Ok(state
            .devices
            .iter()
            .map(|device| DeviceView {
                id: device.id.clone(),
                platform: device.platform.clone(),
                registered_at: device.registered_at.clone(),
            })
            .collect())
    }

    pub fn snapshot(&self) -> Result<Vec<Device>, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "the push device registry is unavailable".to_string())?;
        if let Some(message) = &state.load_error {
            return Err(message.clone());
        }
        Ok(state.devices.clone())
    }

    pub fn remove(&self, id: &str) -> Result<bool, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "the push device registry is unavailable".to_string())?;
        if let Some(message) = &state.load_error {
            return Err(message.clone());
        }
        let devices: Vec<Device> = state
            .devices
            .iter()
            .filter(|device| device.id != id)
            .cloned()
            .collect();
        if devices.len() == state.devices.len() {
            return Ok(false);
        }
        persist(&self.path, &devices)?;
        state.devices = devices;
        Ok(true)
    }

    fn lock(&self) -> Result<MutexGuard<'_, RegistryState>, DeviceError> {
        self.state
            .lock()
            .map_err(|_| DeviceError::Unavailable("the push device registry is unavailable".into()))
    }
}

fn ensure_loaded(state: &RegistryState) -> Result<(), DeviceError> {
    match &state.load_error {
        Some(message) => Err(DeviceError::Unavailable(message.clone())),
        None => Ok(()),
    }
}
