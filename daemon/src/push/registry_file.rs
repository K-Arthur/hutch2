//! Validation and private atomic persistence for the device registry.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::json::{self, Json};
use crate::sha256::sha256_hex;

use super::device_view::{validate_device_name, validate_public_key};
use super::registry::{Device, DeviceError};

const MAX_TOKEN_LEN: usize = 4096;
const MIN_TOKEN_LEN: usize = 8;
const ANDROID: &str = "android";

pub(super) fn validate_platform(platform: &str) -> Result<(), DeviceError> {
    if platform == ANDROID {
        return Ok(());
    }
    if platform == "ios" {
        return Err(DeviceError::UnsupportedPlatform(
            "iOS push registration is not built in this pass; it waits for a Mac".to_string(),
        ));
    }
    Err(DeviceError::UnsupportedPlatform(
        "the push platform must be android in this pass".to_string(),
    ))
}

pub(super) fn validate_token(token: &str) -> Result<(), DeviceError> {
    if token.len() < MIN_TOKEN_LEN || token.len() > MAX_TOKEN_LEN {
        return Err(DeviceError::InvalidToken(
            "the push token length is outside the accepted range".to_string(),
        ));
    }
    if !token.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
        return Err(DeviceError::InvalidToken(
            "the push token contains whitespace or control characters".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn device_id(token: &str) -> String {
    format!("dev-{}", &sha256_hex(token.as_bytes())[..16])
}

pub(super) fn load(path: &Path) -> Result<Vec<Device>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read the push device registry: {error}")),
    };
    let value =
        json::parse(&text).map_err(|_| "the push device registry is malformed".to_string())?;
    let entries = value
        .get("devices")
        .and_then(Json::as_array)
        .ok_or_else(|| "the push device registry has no devices list".to_string())?;
    let mut devices = Vec::with_capacity(entries.len());
    for entry in entries {
        devices.push(parse_device(entry)?);
    }
    Ok(devices)
}

fn parse_device(value: &Json) -> Result<Device, String> {
    let malformed = || "the push device registry is malformed".to_string();
    let object = value.as_object().ok_or_else(malformed)?;
    if !(4..=7).contains(&object.len()) {
        return Err(malformed());
    }
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "id" | "platform"
                | "token"
                | "registered_at"
                | "public_key"
                | "device_name"
                | "paired_at"
        ) {
            return Err(malformed());
        }
    }
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(malformed)
    };
    let id = field("id")?;
    let platform = field("platform")?;
    let token = field("token")?;
    let registered_at = field("registered_at")?;
    if registered_at.is_empty() || platform != ANDROID {
        return Err(malformed());
    }
    validate_platform(&platform).map_err(|_| malformed())?;
    validate_token(&token).map_err(|_| malformed())?;
    if id != device_id(&token) {
        return Err(malformed());
    }
    let pairing = parse_pairing(value)?;
    Ok(Device {
        id,
        platform,
        token,
        registered_at,
        public_key: pairing.public_key,
        device_name: pairing.device_name,
        paired_at: pairing.paired_at,
    })
}

struct PairingFields {
    public_key: Option<String>,
    device_name: Option<String>,
    paired_at: Option<String>,
}

fn parse_pairing(value: &Json) -> Result<PairingFields, String> {
    let malformed = || "the push device registry is malformed".to_string();
    let text = |name: &str| -> Result<Option<String>, String> {
        match value.get(name) {
            None => Ok(None),
            Some(_) => value
                .get(name)
                .and_then(Json::as_str)
                .map(|text| Some(text.to_string()))
                .ok_or_else(malformed),
        }
    };
    let public_key = match text("public_key")? {
        None => None,
        Some(key) => Some(validate_public_key(&key).map_err(|_| malformed())?),
    };
    let device_name = match text("device_name")? {
        None => None,
        Some(name) => Some(validate_device_name(&name).map_err(|_| malformed())?),
    };
    let paired_at = match text("paired_at")? {
        None => None,
        Some(moment) if moment.is_empty() => return Err(malformed()),
        Some(moment) => Some(moment),
    };
    if public_key.is_some() != device_name.is_some() || public_key.is_some() != paired_at.is_some()
    {
        return Err(malformed());
    }
    Ok(PairingFields {
        public_key,
        device_name,
        paired_at,
    })
}

pub(super) fn persist(path: &Path, devices: &[Device]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "the push device registry has no directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create the push registry directory: {error}"))?;
    let entries = devices
        .iter()
        .map(|device| {
            let mut fields = vec![
                ("id".to_string(), Json::string(&device.id)),
                ("platform".to_string(), Json::string(&device.platform)),
                ("token".to_string(), Json::string(&device.token)),
                (
                    "registered_at".to_string(),
                    Json::string(&device.registered_at),
                ),
            ];
            if let Some(public_key) = &device.public_key {
                fields.push(("public_key".to_string(), Json::string(public_key)));
            }
            if let Some(name) = &device.device_name {
                fields.push(("device_name".to_string(), Json::string(name)));
            }
            if let Some(paired_at) = &device.paired_at {
                fields.push(("paired_at".to_string(), Json::string(paired_at)));
            }
            Json::Object(fields)
        })
        .collect();
    let text = Json::object(vec![("devices", Json::Array(entries))]).to_string();
    let temporary = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    write_private(&temporary, &text)?;
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("cannot replace the push device registry: {error}")
    })
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot create the push device registry: {error}"))?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("cannot write the push device registry: {error}"))
}
