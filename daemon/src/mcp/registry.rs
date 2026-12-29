//! Lazy-supervised MCP server registry.
//!
//! Nothing spawns at daemon boot: a server starts on its first tool/schema
//! request, schemas are cached keyed by the config file digest, stdio servers
//! are idle-reaped by a per-server condvar thread that only exists while the
//! server is running, and `close_all`/`shutdown`/Drop tear every process down.
//! Credentials are resolved from Hutch's credential store at spawn time and
//! every log/result line passes through a redactor.
use super::config::{McpServerConfig, load_server, load_servers, server_path};
use super::connection::McpConnection;
use super::content::{McpCallResult, ParseOptions};
use super::http_client::HttpMcpClient;
use super::logs::{LogBuffer, Redactor};
use super::protocol::{McpClient, McpTool};
use super::supervision::{Inner, RunningServer, Slot, SlotState, close_running, reaper_loop};
use crate::json::Json;
use crate::provider::credentials::{CredentialStore, SystemCredentials};
use crate::scrub::SecretScrubber;
use crate::sha256::sha256_hex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
const DEFAULT_WORKSPACE: &str = ".";
pub struct McpRegistry {
    pub(super) app_data: PathBuf,
    pub(super) workspace: PathBuf,
    credentials: Arc<dyn CredentialStore>,
    scrubber: Arc<SecretScrubber>,
    pub(super) inner: Arc<Inner>,
}
impl McpRegistry {
    pub fn new(
        app_data: impl Into<PathBuf>,
        workspace: impl Into<PathBuf>,
        credentials: Arc<dyn CredentialStore>,
        scrubber: Arc<SecretScrubber>,
    ) -> Self {
        Self {
            app_data: app_data.into(),
            workspace: workspace.into(),
            credentials,
            scrubber,
            inner: Arc::new(Inner {
                slots: Mutex::new(HashMap::new()),
                stopped: AtomicBool::new(false),
            }),
        }
    }
    /// Build a registry from app-data using the production credential store.
    pub fn for_app(app_data: &Path, workspace: Option<&Path>) -> Self {
        let credentials: Arc<dyn CredentialStore> =
            Arc::new(SystemCredentials::for_app_data(app_data));
        let scrubber = Arc::new(SecretScrubber::new(app_data, Arc::clone(&credentials)));
        let workspace = workspace
            .map(Path::to_path_buf)
            .unwrap_or_else(|| app_data.join(DEFAULT_WORKSPACE));
        Self::new(app_data, workspace, credentials, scrubber)
    }
    pub fn app_data(&self) -> &Path {
        &self.app_data
    }
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
    pub(super) fn credentials(&self) -> &Arc<dyn CredentialStore> {
        &self.credentials
    }
    pub(super) fn slot(&self, name: &str) -> Result<Arc<Slot>, String> {
        let mut slots = self.inner.slots.lock().unwrap_or_else(|p| p.into_inner());
        Ok(Arc::clone(
            slots
                .entry(name.to_string())
                .or_insert_with(|| Arc::new(Slot::new())),
        ))
    }
    /// Ensure the server is spawned and initialized, returning the sanitized
    /// config and its current file digest. Single-flight under the slot lock.
    fn ensure_started(&self, name: &str) -> Result<(McpServerConfig, String), String> {
        if self.inner.stopped.load(Ordering::SeqCst) {
            return Err("MCP registry is shut down".to_string());
        }
        let config = load_server(&self.app_data, name)?
            .ok_or_else(|| format!("unknown MCP server {name}"))?;
        super::lifecycle::start_allowed(&self.app_data, name)?;
        let stamp = config_stamp(&self.app_data, name, &config);
        let slot = self.slot(name)?;
        let mut state = slot.lock();
        if let Some(running) = &state.running
            && running.config_stamp == stamp
        {
            state.last_used = Some(Instant::now());
            slot.changed.notify_all();
            return Ok((config, stamp));
        }
        if state.running.is_some() {
            close_running(&mut state);
        }
        state.schemas = None;
        state.config_stamp = Some(stamp.clone());
        state.idle_timeout_s = config.idle_timeout_s;
        let logs = LogBuffer::new(self.redactor_for(&config)?);
        let connection = self.build_connection(&config, Arc::clone(&logs))?;
        state.logs = Some(Arc::clone(&logs));
        state.running = Some(RunningServer {
            connection,
            config_stamp: stamp.clone(),
            pid: None,
        });
        let initialized = {
            let running = state.running.as_mut().expect("running just set");
            running
                .connection
                .initialize()
                .map(|_| running.connection.pid())
        };
        match initialized {
            Ok(pid) => {
                if let Some(running) = state.running.as_mut() {
                    running.pid = pid;
                }
                state.spawns += 1;
                state.last_used = Some(Instant::now());
                state.last_error = None;
                self.ensure_reaper(name, &slot, &mut state);
                Ok((config, stamp))
            }
            Err(error) => {
                close_running(&mut state);
                state.last_error = Some(error.clone());
                Err(error)
            }
        }
    }
    fn ensure_reaper(&self, name: &str, slot: &Arc<Slot>, state: &mut SlotState) {
        if state.reaper_active {
            return;
        }
        state.reaper_active = true;
        let _ = name;
        let inner = Arc::downgrade(&self.inner);
        let slot = Arc::clone(slot);
        std::thread::spawn(move || reaper_loop(inner, slot));
    }
    fn redactor_for(&self, config: &McpServerConfig) -> Result<Redactor, String> {
        // Refresh a due sign-in first, so the redactor knows the new token.
        if let Some(reference) = &config.oauth_ref {
            super::oauth::tokens::fresh_access_token(
                self.credentials.as_ref(),
                &self.app_data,
                &config.name,
                reference,
            )?;
        }
        let mut secrets = Vec::new();
        for reference in config.credential_refs() {
            let value = self.credentials.mcp_credential_resolve(&reference)?;
            secrets.push(value);
        }
        Ok(Redactor::new(secrets, Arc::clone(&self.scrubber)))
    }
    fn build_connection(
        &self,
        config: &McpServerConfig,
        logs: Arc<LogBuffer>,
    ) -> Result<McpConnection, String> {
        let mut env = config.env.clone();
        env.entry("HUTCH_WORKSPACE".to_string())
            .or_insert_with(|| self.workspace.to_string_lossy().to_string());
        let mut headers = std::collections::BTreeMap::new();
        for (name, reference) in &config.env_refs {
            let value = self
                .credentials
                .mcp_credential_resolve(reference)
                .map_err(|error| {
                    format!("MCP server {} credential {name}: {error}", config.name)
                })?;
            env.insert(name.clone(), value);
        }
        for (name, reference) in &config.header_refs {
            let value = self
                .credentials
                .mcp_credential_resolve(reference)
                .map_err(|error| format!("MCP server {} header {name}: {error}", config.name))?;
            headers.insert(name.clone(), value);
        }
        if let Some(reference) = &config.oauth_ref {
            let managed = super::oauth::tokens::fresh_access_token(
                self.credentials.as_ref(),
                &self.app_data,
                &config.name,
                reference,
            )?;
            let token = match managed {
                Some(token) => token,
                None => self
                    .credentials
                    .mcp_credential_resolve(reference)
                    .map_err(|error| format!("MCP server {} oauth: {error}", config.name))?,
            };
            headers
                .entry("Authorization".to_string())
                .or_insert_with(|| format!("Bearer {token}"));
        }
        if config.is_http() {
            Ok(McpConnection::Http(Box::new(HttpMcpClient::new(
                config, headers, logs,
            )?)))
        } else {
            Ok(McpConnection::Stdio(Box::new(McpClient::spawn_with(
                config, env, logs,
            )?)))
        }
    }
    /// Call one tool lazily, spawning the server if needed.
    pub fn call_tool_raw(
        &self,
        server: &str,
        tool: &str,
        arguments: Json,
    ) -> Result<McpCallResult, String> {
        let (config, _) = self.ensure_started(server)?;
        let slot = self.slot(server)?;
        let mut state = slot.lock();
        let workspace = self.workspace.clone();
        let opts = ParseOptions {
            server,
            tool,
            workspace: Some(workspace.as_path()),
            content: config.content,
            max_output_bytes: config.max_output_bytes,
        };
        let result = match state.running.as_mut() {
            Some(running) => running.connection.call_tool_with(tool, arguments, &opts),
            None => return Err(format!("MCP server {server} is not running")),
        };
        match result {
            Ok(mut parsed) => {
                if let Some(logs) = &state.logs {
                    parsed.text = logs.redact(&parsed.text);
                }
                state.last_used = Some(Instant::now());
                slot.changed.notify_all();
                Ok(parsed)
            }
            Err(error) => {
                let error = state
                    .logs
                    .as_ref()
                    .map(|logs| logs.redact(&error))
                    .unwrap_or(error);
                if error.contains("timed out") || error.contains("closed") {
                    close_running(&mut state);
                }
                state.last_error = Some(error.clone());
                slot.changed.notify_all();
                Err(error)
            }
        }
    }
    /// List tools with a schema cache keyed by the config digest.
    pub fn list_tools(&self, server: &str) -> Result<Vec<McpTool>, String> {
        let (_config, _stamp) = self.ensure_started(server)?;
        let slot = self.slot(server)?;
        let mut state = slot.lock();
        let cached = state.schemas.clone();
        if let Some(cached) = cached {
            state.last_used = Some(Instant::now());
            slot.changed.notify_all();
            return Ok(cached);
        }
        let listed = match state.running.as_mut() {
            Some(running) => running.connection.list_tools(),
            None => return Err(format!("MCP server {server} is not running")),
        };
        match listed {
            Ok(tools) => {
                let mut tools = tools;
                for tool in &mut tools {
                    tool.canonical_name = super::host::canonical_name(server, &tool.name);
                }
                state.schemas = Some(tools.clone());
                state.last_used = Some(Instant::now());
                slot.changed.notify_all();
                Ok(tools)
            }
            Err(error) => {
                let error = state
                    .logs
                    .as_ref()
                    .map(|logs| logs.redact(&error))
                    .unwrap_or(error);
                close_running(&mut state);
                state.last_error = Some(error.clone());
                Err(error)
            }
        }
    }

    pub fn is_running(&self, server: &str) -> bool {
        let Ok(slot) = self.slot(server) else {
            return false;
        };
        let state = slot.lock();
        state.running.is_some()
    }

    /// Close every running process but keep the registry usable (cancel path).
    pub fn close_all(&self) {
        let slots: Vec<Arc<Slot>> = {
            let map = self.inner.slots.lock().unwrap_or_else(|p| p.into_inner());
            map.values().cloned().collect()
        };
        for slot in slots {
            let mut state = slot.lock();
            close_running(&mut state);
            slot.changed.notify_all();
        }
    }

    /// Close all servers and refuse future spawns (daemon shutdown / Drop).
    pub fn shutdown(&self) {
        self.inner.stopped.store(true, Ordering::SeqCst);
        self.close_all();
        let slots: Vec<Arc<Slot>> = {
            let map = self.inner.slots.lock().unwrap_or_else(|p| p.into_inner());
            map.values().cloned().collect()
        };
        for slot in slots {
            let state = slot.lock();
            slot.changed.notify_all();
            drop(state);
        }
    }

    /// Invalidate schema caches and close all processes after config changes.
    pub fn reload(&self) -> Result<(), String> {
        super::config::load_servers_report(&self.app_data)?;
        self.close_all();
        let slots: Vec<Arc<Slot>> = {
            let map = self.inner.slots.lock().unwrap_or_else(|p| p.into_inner());
            map.values().cloned().collect()
        };
        for slot in slots {
            let mut state = slot.lock();
            state.schemas = None;
            state.config_stamp = None;
            state.last_error = None;
        }
        Ok(())
    }

    pub fn reload_offline(app_data: &Path) -> Result<(), String> {
        load_servers(app_data).map(|_| ())
    }
}

impl Drop for McpRegistry {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn config_stamp(app_data: &Path, name: &str, config: &McpServerConfig) -> String {
    match std::fs::read(server_path(app_data, name)) {
        Ok(bytes) => sha256_hex(&bytes),
        Err(_) => sha256_hex(config.to_json().to_string().as_bytes()),
    }
}
