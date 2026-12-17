//! Paired-session metadata persisted by the shell.
//!
//! Only non-secret bridge state lives here: the loopback base URL, the paired
//! device id, the device name and the paired time. The channel bearer token
//! stays in the secure storage plugin's `channel_token` slot, shared with the
//! cold lock-screen receiver.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::daemon_client::DaemonAddress;

/// Non-secret state of one paired phone session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedSession {
    pub base_url: String,
    pub device_id: String,
    pub device_name: String,
    pub paired_at: String,
}

/// Resolve the app data directory that holds the shell session file.
pub fn app_data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|error| format!("app data directory unavailable: {error}"))
}

/// Path of the persisted session file inside the app data directory.
pub fn session_path(app_data: &Path) -> PathBuf {
    app_data.join("mobile").join("session.json")
}

/// Load the persisted session, rejecting malformed values instead of guessing.
pub fn load(app_data: &Path) -> Result<Option<PairedSession>, String> {
    let path = session_path(app_data);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read the paired session: {error}")),
    };
    let session: PairedSession = serde_json::from_str(&text)
        .map_err(|error| format!("paired session is malformed: {error}"))?;
    validate(&session).map_err(|message| format!("paired session is invalid: {message}"))?;
    Ok(Some(session))
}

/// Save the session atomically so a mid-write kill never truncates it.
pub fn save(app_data: &Path, session: &PairedSession) -> Result<(), String> {
    validate(session)?;
    let path = session_path(app_data);
    let parent = path
        .parent()
        .ok_or_else(|| "session path has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create the session folder: {error}"))?;
    let text = serde_json::to_string_pretty(session)
        .map_err(|error| format!("cannot serialize the paired session: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text + "\n")
        .map_err(|error| format!("cannot write the paired session: {error}"))?;
    fs::rename(&temporary, &path)
        .map_err(|error| format!("cannot replace the paired session: {error}"))
}

/// Remove the persisted session; a missing file counts as already clear.
pub fn clear(app_data: &Path) -> Result<(), String> {
    match fs::remove_file(session_path(app_data)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot clear the paired session: {error}")),
    }
}

/// Load the session file, migrating the S3.1b/S3.2 bridge prefs on first run.
pub fn load_or_migrate<R: Runtime>(
    app: &AppHandle<R>,
    app_data: &Path,
) -> Result<Option<PairedSession>, String> {
    if let Some(session) = load(app_data)? {
        return Ok(Some(session));
    }
    let Ok(state) = hutch_push::bridge_state(app) else {
        return Ok(None);
    };
    let (Some(base_url), Some(device_id)) = (state.base_url, state.device_id) else {
        return Ok(None);
    };
    let session = PairedSession {
        base_url,
        device_id,
        device_name: "Android phone".to_string(),
        paired_at: String::new(),
    };
    validate(&session)?;
    save(app_data, &session)?;
    Ok(Some(session))
}

/// Reject values the daemon would refuse before they reach storage or URLs.
pub fn validate(session: &PairedSession) -> Result<(), String> {
    DaemonAddress::parse(&session.base_url)?;
    if !valid_identifier(&session.device_id, 80) {
        return Err("the paired device id is malformed".to_string());
    }
    let name_ok = !session.device_name.trim().is_empty()
        && session.device_name.chars().count() <= 64
        && !session.device_name.chars().any(char::is_control);
    if !name_ok {
        return Err("the device name is malformed".to_string());
    }
    if session.paired_at.chars().any(char::is_control) {
        return Err("the paired time is malformed".to_string());
    }
    Ok(())
}

fn valid_identifier(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(1);

    fn temp_dir() -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("hutch-mobile-session-{}-{id}", std::process::id()))
    }

    fn sample() -> PairedSession {
        PairedSession {
            base_url: "http://127.0.0.1:8787".to_string(),
            device_id: "dev-abc".to_string(),
            device_name: "Android phone".to_string(),
            paired_at: "2026-12-17T03:00:00.000Z".to_string(),
        }
    }

    #[test]
    fn saves_loads_and_clears_a_session() {
        let dir = temp_dir();
        assert_eq!(load(&dir).expect("empty load"), None);
        save(&dir, &sample()).expect("save");
        assert_eq!(load(&dir).expect("load").as_ref(), Some(&sample()));
        clear(&dir).expect("clear");
        assert_eq!(load(&dir).expect("load after clear"), None);
        clear(&dir).expect("clear again");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn malformed_sessions_are_rejected() {
        let dir = temp_dir();
        let path = session_path(&dir);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(&path, "{\"base_url\":\"http://10.0.0.2:8787\"").expect("write");
        assert!(load(&dir).is_err());
        let mut bad = sample();
        bad.device_id = "bad id".to_string();
        assert!(validate(&bad).is_err());
        bad = sample();
        bad.device_name = String::new();
        assert!(validate(&bad).is_err());
        bad = sample();
        bad.base_url = "http://127.0.0.1:8787\nX: y".to_string();
        assert!(validate(&bad).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
