//! The Android device registry (`<app-data>/push/devices.json`).
//!
//! Tokens are push addresses and are treated as sensitive: they are never
//! returned by the channel routes or written to logs, and the registry file is
//! created 0600 on Unix. The same record holds a paired phone's public key,
//! device name and pairing moment; pairing updates the token-derived record
//! rather than creating a second one. A malformed registry fails closed instead
//! of being overwritten.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::time::now_rfc3339;

use super::device_view::{DeviceView, validate_device_name, validate_public_key};
use super::registry_file::{device_id, load, persist, validate_platform, validate_token};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceError {
    InvalidToken(String),
    UnsupportedPlatform(String),
    InvalidPublicKey(String),
    InvalidName(String),
    Unavailable(String),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToken(message)
            | Self::UnsupportedPlatform(message)
            | Self::InvalidPublicKey(message)
            | Self::InvalidName(message)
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
    pub public_key: Option<String>,
    pub device_name: Option<String>,
    pub paired_at: Option<String>,
}

impl Device {
    pub fn is_paired(&self) -> bool {
        self.public_key.is_some()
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
                public_key: None,
                device_name: None,
                paired_at: None,
            });
        }
        persist(&self.path, &devices).map_err(DeviceError::Unavailable)?;
        state.devices = devices;
        let view = state
            .devices
            .iter()
            .find(|device| device.id == id)
            .map(DeviceView::from_device)
            .ok_or_else(|| DeviceError::Unavailable("the device disappeared".to_string()))?;
        Ok(view)
    }

    /// Pair a phone onto the existing device record for its push token. The
    /// public key is normalized to lowercase hex; the private key never exists
    /// on this side. Re-pairing the same token replaces the key and moment.
    pub fn pair_device(
        &self,
        platform: &str,
        token: &str,
        public_key: &str,
        device_name: &str,
    ) -> Result<DeviceView, DeviceError> {
        validate_platform(platform)?;
        validate_token(token)?;
        let public_key = validate_public_key(public_key)?;
        let device_name = validate_device_name(device_name)?;
        let mut state = self.lock()?;
        ensure_loaded(&state)?;
        let now = now_rfc3339();
        let id = device_id(token);
        let mut devices = state.devices.clone();
        if let Some(existing) = devices.iter_mut().find(|device| device.id == id) {
            existing.platform = platform.to_string();
            existing.public_key = Some(public_key);
            existing.device_name = Some(device_name);
            existing.paired_at = Some(now.clone());
        } else {
            devices.push(Device {
                id: id.clone(),
                platform: platform.to_string(),
                token: token.to_string(),
                registered_at: now.clone(),
                public_key: Some(public_key),
                device_name: Some(device_name),
                paired_at: Some(now.clone()),
            });
        }
        persist(&self.path, &devices).map_err(DeviceError::Unavailable)?;
        state.devices = devices;
        let paired = state
            .devices
            .iter()
            .find(|device| device.id == id)
            .map(DeviceView::from_device)
            .ok_or_else(|| DeviceError::Unavailable("the device disappeared".to_string()))?;
        Ok(paired)
    }

    pub fn list(&self) -> Result<Vec<DeviceView>, DeviceError> {
        let state = self.lock()?;
        ensure_loaded(&state)?;
        Ok(state.devices.iter().map(DeviceView::from_device).collect())
    }

    pub fn paired(&self) -> Result<Vec<DeviceView>, DeviceError> {
        let state = self.lock()?;
        ensure_loaded(&state)?;
        Ok(state
            .devices
            .iter()
            .filter(|device| device.is_paired())
            .map(DeviceView::from_device)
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

    pub fn device(&self, id: &str) -> Result<Option<Device>, String> {
        let devices = self.snapshot()?;
        Ok(devices.into_iter().find(|device| device.id == id))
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
