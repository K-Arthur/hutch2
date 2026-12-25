//! Read-only daemon views over the lazy MCP registry: status and scrubbed logs.

use crate::json::Json;

use super::config::load_servers;
use super::registry::McpRegistry;

impl McpRegistry {
    /// Configured server status with sanitized config and runtime fields.
    pub fn status(&self) -> Result<Json, String> {
        let configs = load_servers(&self.app_data)?;
        let mut views = Vec::new();
        for config in configs {
            let slot = self.slot(&config.name)?;
            let state = slot.lock();
            let running = state.running.as_ref();
            let logs = state
                .logs
                .as_ref()
                .map(|logs| logs.tail(5))
                .unwrap_or_default();
            let mut entries = match config.to_json() {
                Json::Object(entries) => entries,
                _ => Vec::new(),
            };
            entries.push(("running".to_string(), Json::from(running.is_some())));
            entries.push((
                "pid".to_string(),
                running
                    .and_then(|item| item.pid)
                    .map(Json::from)
                    .unwrap_or(Json::Null),
            ));
            entries.push(("spawns".to_string(), Json::from(state.spawns)));
            entries.push((
                "tools_cached".to_string(),
                Json::from(state.schemas.as_ref().map(Vec::len).unwrap_or(0)),
            ));
            entries.push((
                "last_error".to_string(),
                Json::from(state.last_error.clone()),
            ));
            entries.push((
                "logs_tail".to_string(),
                Json::Array(logs.iter().map(Json::string).collect()),
            ));
            views.push(Json::Object(entries));
        }
        Ok(Json::Array(views))
    }

    pub fn server_logs(&self, server: &str) -> Result<Json, String> {
        let slot = self.slot(server)?;
        let state = slot.lock();
        let lines = state
            .logs
            .as_ref()
            .map(|logs| logs.tail(50))
            .unwrap_or_default();
        Ok(Json::object(vec![
            ("server", Json::string(server)),
            (
                "lines",
                Json::Array(lines.iter().map(Json::string).collect()),
            ),
        ]))
    }
}
