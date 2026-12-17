//! Redacted device views and paired device field validation.

use crate::json::Json;

use super::hex;
use super::registry::{Device, DeviceError};

/// Length of an Ed25519 public key in bytes.
const PUBLIC_KEY_BYTES: usize = 32;
const MAX_DEVICE_NAME: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub id: String,
    pub platform: String,
    pub registered_at: String,
    pub device_name: Option<String>,
    pub paired_at: Option<String>,
}

impl DeviceView {
    pub fn paired(&self) -> bool {
        self.paired_at.is_some()
    }

    pub fn to_json(&self) -> Json {
        let mut entries = vec![
            ("id".to_string(), Json::string(&self.id)),
            ("platform".to_string(), Json::string(&self.platform)),
            (
                "registered_at".to_string(),
                Json::string(&self.registered_at),
            ),
            ("paired".to_string(), Json::from(self.paired())),
        ];
        if let Some(name) = &self.device_name {
            entries.push(("name".to_string(), Json::string(name)));
        }
        if let Some(paired_at) = &self.paired_at {
            entries.push(("paired_at".to_string(), Json::string(paired_at)));
        }
        Json::Object(entries)
    }

    pub(super) fn from_device(device: &Device) -> Self {
        Self {
            id: device.id.clone(),
            platform: device.platform.clone(),
            registered_at: device.registered_at.clone(),
            device_name: device.device_name.clone(),
            paired_at: device.paired_at.clone(),
        }
    }
}

pub(super) fn validate_public_key(public_key: &str) -> Result<String, DeviceError> {
    if !hex::is_hex_bytes(public_key, PUBLIC_KEY_BYTES) {
        return Err(DeviceError::InvalidPublicKey(
            "the device public key must be 64 hex characters".to_string(),
        ));
    }
    hex::normalize(public_key).map_err(DeviceError::InvalidPublicKey)
}

pub(super) fn validate_device_name(name: &str) -> Result<String, DeviceError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_DEVICE_NAME {
        return Err(DeviceError::InvalidName(
            "the device name must be between 1 and 64 characters".to_string(),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(DeviceError::InvalidName(
            "the device name contains control characters".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}
