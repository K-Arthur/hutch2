//! Read-only daemon views over the lazy MCP registry: status and scrubbed logs.

use crate::json::Json;

use super::config::{McpServerConfig, load_servers_report};
use super::lifecycle;
use super::registry::McpRegistry;

impl McpRegistry {
    /// Configured server status with sanitized config and runtime fields.
    pub fn status(&self) -> Result<Json, String> {
        let (configs, broken) = load_servers_report(&self.app_data)?;
        let mut views = Vec::new();
        for (name, error) in broken {
            views.push(Json::object(vec![
                ("name", Json::string(&name)),
                ("state", Json::string("failed")),
                ("config_error", Json::string(&error)),
            ]));
        }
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
            drop(state);
            entries.extend(self.lifecycle_fields(&config));
            views.push(Json::Object(entries));
        }
        Ok(Json::Array(views))
    }

    fn lifecycle_fields(&self, config: &McpServerConfig) -> Vec<(String, Json)> {
        let record = match lifecycle::load(&self.app_data, &config.name) {
            Ok(record) => record,
            Err(error) => {
                return vec![
                    ("state".to_string(), Json::string("failed")),
                    ("state_error".to_string(), Json::string(&error)),
                ];
            }
        };
        let state = lifecycle::state(config, &record, self.signed_in(config));
        let names = |set: &std::collections::BTreeSet<String>| {
            Json::Array(set.iter().map(Json::string).collect())
        };
        vec![
            ("state".to_string(), Json::string(state.as_str())),
            (
                "check".to_string(),
                Json::object(vec![
                    ("checked_at", Json::from(record.checked_at.clone())),
                    (
                        "passed",
                        record.check_passed.map(Json::from).unwrap_or(Json::Null),
                    ),
                    ("error", Json::from(record.check_error.clone())),
                ]),
            ),
            (
                "consented".to_string(),
                Json::from(
                    record
                        .consent_digest
                        .as_deref()
                        .is_some_and(|d| !d.is_empty()),
                ),
            ),
            ("parked_tools".to_string(), names(&record.parked)),
            ("tools_off".to_string(), names(&record.tools_off)),
        ]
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
