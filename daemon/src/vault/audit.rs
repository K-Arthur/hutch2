//! Tamper-evident Vault audit log. Each line is an entry whose MAC covers the
//! previous MAC and every field; keys are identified per entry so staged key
//! rotation can verify old entries until they are re-MACed.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::json::{self, Json};

use super::crypto;
use super::error::VaultError;
use super::key::KeyRing;
use super::store::{ensure_vault_dir, restrict_file, write_atomic};

const GENESIS: &str = "genesis";
const MAX_AUDIT_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub seq: u64,
    pub ts: u64,
    pub action: String,
    pub actor: String,
    pub record: String,
    pub revision: Option<u64>,
    pub outcome: String,
    pub detail: Option<String>,
    pub key_id: String,
    pub prev_mac: String,
    pub mac: String,
}

pub struct AuditEvent<'a> {
    pub action: &'a str,
    pub actor: &'a str,
    pub record: &'a str,
    pub revision: Option<u64>,
    pub outcome: &'a str,
    pub detail: Option<&'a str>,
}

impl AuditEntry {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("seq", Json::from(self.seq)),
            ("ts", Json::from(self.ts)),
            ("action", Json::string(&self.action)),
            ("actor", Json::string(&self.actor)),
            ("record", Json::string(&self.record)),
            (
                "revision",
                self.revision.map(Json::from).unwrap_or(Json::Null),
            ),
            ("outcome", Json::string(&self.outcome)),
            (
                "detail",
                self.detail
                    .as_deref()
                    .map(Json::string)
                    .unwrap_or(Json::Null),
            ),
            ("key_id", Json::string(&self.key_id)),
            ("prev_mac", Json::string(&self.prev_mac)),
            ("mac", Json::string(&self.mac)),
        ])
    }

    pub fn from_json(value: &Json) -> Result<Self, VaultError> {
        let required = |name: &str| {
            value
                .get(name)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| {
                    VaultError::AuditTampered("the audit entry is malformed".to_string())
                })
        };
        Ok(Self {
            seq: value.get("seq").and_then(Json::as_u64).ok_or_else(|| {
                VaultError::AuditTampered("the audit entry has no sequence".to_string())
            })?,
            ts: value.get("ts").and_then(Json::as_u64).unwrap_or(0),
            action: required("action")?,
            actor: required("actor")?,
            record: required("record")?,
            revision: value.get("revision").and_then(Json::as_u64),
            outcome: required("outcome")?,
            detail: value
                .get("detail")
                .and_then(Json::as_str)
                .map(str::to_string),
            key_id: required("key_id")?,
            prev_mac: required("prev_mac")?,
            mac: required("mac")?,
        })
    }

    pub fn view(&self) -> Json {
        self.to_json()
    }
}

pub fn load_verified(path: &Path, ring: &KeyRing) -> Result<Vec<AuditEntry>, VaultError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(VaultError::Io(format!(
                "cannot inspect the vault audit log: {error}"
            )));
        }
    };
    if metadata.len() > MAX_AUDIT_BYTES {
        return Err(VaultError::AuditTampered(
            "the vault audit log is too large".to_string(),
        ));
    }
    let text = fs::read_to_string(path)
        .map_err(|error| VaultError::Io(format!("cannot read the vault audit log: {error}")))?;
    let mut entries = Vec::new();
    let mut prev_mac = GENESIS.to_string();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let value = json::parse(line).map_err(|_| {
            VaultError::AuditTampered("the vault audit log is not valid JSON".to_string())
        })?;
        let entry = AuditEntry::from_json(&value)?;
        if entry.seq != index as u64 + 1 || entry.prev_mac != prev_mac {
            return Err(VaultError::AuditTampered(
                "the vault audit chain is broken".to_string(),
            ));
        }
        verify_entry(&entry, ring)?;
        prev_mac = entry.mac.clone();
        entries.push(entry);
    }
    Ok(entries)
}

pub fn append(
    app_data: &Path,
    path: &Path,
    ring: &KeyRing,
    event: AuditEvent<'_>,
) -> Result<AuditEntry, VaultError> {
    let last = last_verified(path, ring)?;
    let key = ring.active().ok_or_else(|| {
        VaultError::KeyUnavailable("the vault has no active master key".to_string())
    })?;
    let seq = last.as_ref().map_or(1, |entry| entry.seq + 1);
    let prev_mac = last
        .as_ref()
        .map_or_else(|| GENESIS.to_string(), |entry| entry.mac.clone());
    let mut entry = AuditEntry {
        seq,
        ts: now_unix(),
        action: event.action.to_string(),
        actor: event.actor.to_string(),
        record: event.record.to_string(),
        revision: event.revision,
        outcome: event.outcome.to_string(),
        detail: event.detail.map(str::to_string),
        key_id: key.id().to_string(),
        prev_mac,
        mac: String::new(),
    };
    entry.mac = compute_mac(&entry, key.bytes(), key.id())?;
    ensure_vault_dir(app_data)?;
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| VaultError::Io(format!("cannot open the vault audit log: {error}")))?;
    writeln!(file, "{}", entry.to_json())
        .and_then(|_| file.sync_data())
        .map_err(|error| {
            VaultError::Io(format!("cannot append to the vault audit log: {error}"))
        })?;
    restrict_file(path)?;
    Ok(entry)
}

/// Rewrite every entry's MAC under the active key after a rewrap. Entries keep
/// their sequence, timestamp and payload; only key_id/mac change.
pub fn rewrite_macs(path: &Path, ring: &KeyRing, entries: &[AuditEntry]) -> Result<(), VaultError> {
    let key = ring.active().ok_or_else(|| {
        VaultError::KeyUnavailable("the vault has no active master key".to_string())
    })?;
    let mut prev_mac = GENESIS.to_string();
    let mut text = String::new();
    for (index, existing) in entries.iter().enumerate() {
        let mut entry = existing.clone();
        entry.seq = index as u64 + 1;
        entry.key_id = key.id().to_string();
        entry.prev_mac = prev_mac;
        entry.mac = compute_mac(&entry, key.bytes(), key.id())?;
        prev_mac = entry.mac.clone();
        text.push_str(&entry.to_json().to_string());
        text.push('\n');
    }
    let parent = path
        .parent()
        .ok_or_else(|| VaultError::Io("the vault audit log has no parent folder".to_string()))?;
    fs::create_dir_all(parent)
        .map_err(|error| VaultError::Io(format!("cannot create the vault folder: {error}")))?;
    write_atomic(path, &text)
}

pub fn entries_view(entries: &[AuditEntry]) -> Json {
    Json::object(vec![(
        "entries",
        Json::Array(entries.iter().map(AuditEntry::view).collect()),
    )])
}

fn last_verified(path: &Path, ring: &KeyRing) -> Result<Option<AuditEntry>, VaultError> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)
        .map_err(|error| VaultError::Io(format!("cannot read the vault audit log: {error}")))?;
    let Some(last_line) = text.lines().rev().find(|line| !line.trim().is_empty()) else {
        return Ok(None);
    };
    let value = json::parse(last_line).map_err(|_| {
        VaultError::AuditTampered("the vault audit log is not valid JSON".to_string())
    })?;
    let entry = AuditEntry::from_json(&value)?;
    verify_entry(&entry, ring)?;
    Ok(Some(entry))
}

fn verify_entry(entry: &AuditEntry, ring: &KeyRing) -> Result<(), VaultError> {
    let key = ring.get(&entry.key_id).ok_or_else(|| {
        VaultError::KeyUnavailable(format!(
            "the vault audit log is sealed with key {} which is not in the key ring",
            entry.key_id
        ))
    })?;
    let input = mac_input(entry, &entry.prev_mac);
    let audit_key = crypto::derive_audit_key(key.bytes())?;
    if !crypto::hmac_verify(&audit_key, &input, &entry.mac) {
        return Err(VaultError::AuditTampered(
            "the vault audit log failed integrity verification".to_string(),
        ));
    }
    Ok(())
}

fn compute_mac(entry: &AuditEntry, master: &[u8; 32], key_id: &str) -> Result<String, VaultError> {
    let input = mac_input(entry, &entry.prev_mac);
    let audit_key = crypto::derive_audit_key(master)?;
    let _ = key_id;
    let mac = crypto::hmac_sha256(&audit_key, &input)?;
    Ok(crypto::encode_hex(&mac))
}

fn mac_input(entry: &AuditEntry, prev_mac: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for field in [
        entry.seq.to_string(),
        entry.ts.to_string(),
        entry.action.clone(),
        entry.actor.clone(),
        entry.record.clone(),
        entry
            .revision
            .map(|value| value.to_string())
            .unwrap_or_default(),
        entry.outcome.clone(),
        entry.detail.clone().unwrap_or_default(),
        entry.key_id.clone(),
        prev_mac.to_string(),
    ] {
        out.extend_from_slice(&(field.len() as u64).to_be_bytes());
        out.extend_from_slice(field.as_bytes());
    }
    out
}

fn now_unix() -> u64 {
    u64::try_from(crate::time::unix_millis() / 1000).unwrap_or(0)
}
