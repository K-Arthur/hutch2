use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::entry;
use super::paths::{self, MAX_FILE_BYTES};
use super::server::{self, ServerHandle, Session, Sessions};
use super::watch;
use super::{ChangeSink, PreviewError};

const TOKEN_BYTES: usize = 16;
const HEX: &[u8; 16] = b"0123456789abcdef";

/// Successful preview open result used by the Tauri command layer.
#[derive(Debug)]
pub struct Opened {
    pub preview_id: String,
    pub url: String,
    pub filename: String,
    pub relative_path: String,
}

struct Inner {
    server: Option<ServerHandle>,
    sessions: Sessions,
}

/// Owns the shared loopback preview server and active preview sessions.
pub struct PreviewManager {
    inner: Mutex<Inner>,
}

impl Default for PreviewManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                server: None,
                sessions: Arc::new(Mutex::new(HashMap::new())),
            }),
        }
    }

    pub fn open(
        &self,
        app_data: &Path,
        file_id: &str,
        sink: ChangeSink,
    ) -> Result<Opened, PreviewError> {
        let entry = entry::resolve_file(app_data, file_id)?;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| server_error("The preview server is unavailable."))?;
        prune_expired(&inner.sessions);
        if inner.server.is_none() {
            inner.server = Some(server::start(Arc::clone(&inner.sessions))?);
        }
        let port = inner
            .server
            .as_ref()
            .map(ServerHandle::port)
            .ok_or_else(|| server_error("The preview server is unavailable."))?;
        let token = generate_token(&inner.sessions)?;
        let session = Arc::new(Session::new(
            token.clone(),
            entry.workspace_root.clone(),
            entry.app_data_root.clone(),
            entry.relative.clone(),
            entry.absolute.clone(),
        ));
        let handle = watch::spawn(Arc::clone(&session), sink);
        session.set_watcher(handle);
        if let Ok(mut sessions) = inner.sessions.lock() {
            sessions.insert(token.clone(), session);
        }
        let encoded = paths::encode_relative_path(&entry.relative);
        let url = format!("http://127.0.0.1:{port}/p/{token}/{encoded}");
        let filename = entry
            .absolute
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file.html")
            .to_string();
        Ok(Opened {
            preview_id: token,
            url,
            filename,
            relative_path: entry.relative,
        })
    }

    pub fn open_media(&self, app_data: &Path, target: &str) -> Result<Opened, PreviewError> {
        self.serve_entry(entry::resolve_workspace_media(app_data, target)?)
    }

    /// A QC contact sheet, served from the QC folder alone. It is the only way
    /// the webview can show a frame the daemon wrote outside the workspace.
    pub fn open_qc_frame(&self, app_data: &Path, target: &str) -> Result<Opened, PreviewError> {
        self.serve_entry(entry::resolve_qc_frame(app_data, target)?)
    }

    fn serve_entry(&self, entry: entry::Entry) -> Result<Opened, PreviewError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| server_error("The preview server is unavailable."))?;
        prune_expired(&inner.sessions);
        if inner.server.is_none() {
            inner.server = Some(server::start(Arc::clone(&inner.sessions))?);
        }
        let port = inner
            .server
            .as_ref()
            .map(ServerHandle::port)
            .ok_or_else(|| server_error("The preview server is unavailable."))?;
        let token = generate_token(&inner.sessions)?;
        let session = Arc::new(Session::new(
            token.clone(),
            entry.workspace_root.clone(),
            entry.app_data_root.clone(),
            entry.relative.clone(),
            entry.absolute.clone(),
        ));
        if let Ok(mut sessions) = inner.sessions.lock() {
            sessions.insert(token.clone(), session);
        }
        let encoded = paths::encode_relative_path(&entry.relative);
        let url = format!("http://127.0.0.1:{port}/p/{token}/{encoded}");
        let filename = entry
            .absolute
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("media")
            .to_string();
        Ok(Opened {
            preview_id: token,
            url,
            filename,
            relative_path: entry.relative,
        })
    }

    pub fn close(&self, preview_id: &str) -> bool {
        let removed = self
            .inner
            .lock()
            .ok()
            .and_then(|inner| inner.sessions.lock().ok()?.remove(preview_id));
        if let Some(session) = removed {
            session.stop_watcher();
            true
        } else {
            false
        }
    }

    pub fn shutdown(&self) {
        let drained = self.inner.lock().ok().map(|mut inner| {
            let server = inner.server.take();
            let sessions = inner
                .sessions
                .lock()
                .ok()
                .map(|mut map| map.drain().map(|(_, session)| session).collect::<Vec<_>>())
                .unwrap_or_default();
            (server, sessions)
        });
        if let Some((server, sessions)) = drained {
            for session in sessions {
                session.stop_watcher();
            }
            drop(server);
        }
    }

    pub fn open_in_browser(&self, preview_id: &str) -> Result<(), String> {
        let session = active_session(&self.inner, preview_id)
            .ok_or_else(|| "That preview is no longer open.".to_string())?;
        let resolved = paths::resolve_entry(
            &session.workspace_root,
            session.app_data_root.as_deref(),
            &session.entry_absolute,
        )
        .map_err(|_| {
            "The previewed file is no longer available inside the workspace.".to_string()
        })?;
        if !entry::is_html_path(&resolved.absolute) {
            return Err("Only HTML files can open in the browser from a preview.".to_string());
        }
        crate::platform::open_path(&resolved.absolute)
    }

    pub fn source_text(&self, app_data: &Path, file_id: &str) -> Result<String, PreviewError> {
        let entry = entry::resolve_file(app_data, file_id)?;
        let bytes = fs::read(&entry.absolute).map_err(|_| {
            PreviewError::new("missing", "That file could not be read for source view.")
        })?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(PreviewError::new(
                "too_large",
                "This file is larger than 32 MiB, so its source cannot be shown.",
            ));
        }
        String::from_utf8(bytes).map_err(|_| {
            PreviewError::new(
                "not_utf8",
                "This file is not valid UTF-8 text, so its source cannot be shown.",
            )
        })
    }

    #[cfg(test)]
    pub(super) fn force_expire(&self, preview_id: &str) -> bool {
        let session = active_session(&self.inner, preview_id);
        if let Some(session) = session {
            session.force_expired();
            true
        } else {
            false
        }
    }
}

fn active_session(inner: &Mutex<Inner>, preview_id: &str) -> Option<Arc<Session>> {
    let inner = inner.lock().ok()?;
    let sessions = inner.sessions.lock().ok()?;
    sessions.get(preview_id).cloned()
}

fn prune_expired(sessions: &Sessions) {
    let expired = sessions
        .lock()
        .ok()
        .map(|mut map| {
            let keys: Vec<String> = map
                .iter()
                .filter(|(_, session)| session.is_expired())
                .map(|(key, _)| key.clone())
                .collect();
            keys.into_iter()
                .filter_map(|key| map.remove(&key))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for session in expired {
        session.stop_watcher();
    }
}

fn server_error(message: &str) -> PreviewError {
    PreviewError::new("server_error", message)
}

fn generate_token(sessions: &Sessions) -> Result<String, PreviewError> {
    for _ in 0..4 {
        let mut bytes = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes).map_err(|_| {
            PreviewError::new("server_error", "The system random source is unavailable.")
        })?;
        let mut token = String::with_capacity(TOKEN_BYTES * 2);
        for byte in bytes {
            token.push(HEX[(byte >> 4) as usize] as char);
            token.push(HEX[(byte & 0x0f) as usize] as char);
        }
        let taken = sessions
            .lock()
            .map(|map| map.contains_key(&token))
            .unwrap_or(true);
        if !taken {
            return Ok(token);
        }
    }
    Err(server_error("A preview token could not be created."))
}

/// Validate an external link target before handing it to the OS opener. Only
/// plain http(s) URLs without credentials, whitespace or control characters
/// are accepted; the command layer passes the result to `platform::open_url`.
pub fn validate_external_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    if url.is_empty() {
        return Err("No link was provided.".to_string());
    }
    if url
        .chars()
        .any(|character| character.is_control() || character.is_whitespace() || character == '\\')
    {
        return Err("Only plain http(s) links can open.".to_string());
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| "Only http(s) links can open.".to_string())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("Only plain http(s) links can open.".to_string());
    }
    Ok(url.to_string())
}
