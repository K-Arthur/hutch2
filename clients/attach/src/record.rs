use std::path::{Path, PathBuf};

use serde_json::Value;

pub(crate) fn state_dir(app_data: &Path) -> PathBuf {
    app_data.join("state")
}

/// What `state/daemon.json` says about the command that holds the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub pid: u32,
    pub role: String,
    /// Known once the daemon is listening.
    pub port: Option<u16>,
    /// Whether its token is the one in `state/channel-token`.
    pub shareable: bool,
}

/// The record, if there is a readable one. It can outlive a crashed holder, so it
/// is a place to look and never proof that anything is running.
pub fn read_record(app_data: &Path) -> Option<Record> {
    let text = std::fs::read_to_string(state_dir(app_data).join("daemon.json")).ok()?;
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    Some(Record {
        pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
        role: value.get("role")?.as_str()?.to_string(),
        port: value
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|port| u16::try_from(port).ok()),
        shareable: value.get("shareable").and_then(Value::as_bool) == Some(true),
    })
}

/// The token in `state/channel-token`, the one a daemon started without its own
/// token uses.
pub fn read_token(app_data: &Path) -> Option<String> {
    let text = std::fs::read_to_string(state_dir(app_data).join("channel-token")).ok()?;
    let token = text.trim();
    (!token.is_empty()).then(|| token.to_string())
}

/// A daemon that looks attachable from its record and the token file. The client
/// still has to ask it: the record can be a crashed daemon's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub pid: u32,
    pub port: u16,
    pub token: String,
}

pub fn candidate(app_data: &Path) -> Option<Candidate> {
    let record = read_record(app_data)?;
    if record.role != "serve" || !record.shareable {
        return None;
    }
    Some(Candidate {
        pid: record.pid,
        port: record.port?,
        token: read_token(app_data)?,
    })
}
