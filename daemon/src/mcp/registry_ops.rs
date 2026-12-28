//! Per-server operations on the lazy registry: closing one server, the real
//! check (`initialize` plus `tools/list`) that is the only way to `ready`, and
//! the sign-in probe the lifecycle state needs.

use crate::json::Json;

use super::config::load_server;
use super::lifecycle::{self, Verifying};
use super::registry::McpRegistry;
use super::supervision::close_running;

impl McpRegistry {
    /// Close one server's process (the per-server cancel path); others keep
    /// running. The cached tool list goes too, so the next use lists again.
    pub fn close_server(&self, name: &str) -> Result<(), String> {
        let slot = self.slot(name)?;
        let mut state = slot.lock();
        close_running(&mut state);
        state.schemas = None;
        slot.changed.notify_all();
        Ok(())
    }

    pub fn credential_store(
        &self,
    ) -> std::sync::Arc<dyn crate::provider::credentials::CredentialStore> {
        std::sync::Arc::clone(self.credentials())
    }

    /// True when every credential the server needs is in the store. Values
    /// are never read here, only their presence.
    pub fn signed_in(&self, config: &super::McpServerConfig) -> bool {
        config.credential_refs().iter().all(|reference| {
            self.credentials()
                .mcp_credential_present(reference)
                .unwrap_or(false)
        })
    }

    /// Start the server fresh, list its tools and record the result. Changed
    /// or new tools are parked. Fails with `check_in_progress` while another
    /// check of the same server runs.
    pub fn verify(&self, name: &str) -> Result<Json, String> {
        let config = load_server(&self.app_data, name)?
            .ok_or_else(|| format!("unknown MCP server {name}"))?;
        let _guard = Verifying::begin(name).ok_or_else(|| "check_in_progress".to_string())?;
        lifecycle::start_allowed(&self.app_data, name)?;
        if !self.signed_in(&config) {
            return Err(format!(
                "MCP server {name} needs sign-in before it can be checked"
            ));
        }
        self.close_server(name)?;
        let mut record = lifecycle::load(&self.app_data, name)?;
        record.checked_at = Some(crate::time::now_rfc3339());
        let listed = self.list_tools(name);
        let result = match &listed {
            Ok(tools) => {
                let parked = lifecycle::apply_listing(&mut record, tools);
                record.check_passed = Some(true);
                record.check_error = None;
                Ok(parked)
            }
            Err(error) => {
                record.check_passed = Some(false);
                record.check_error = Some(error.clone());
                Err(error.clone())
            }
        };
        lifecycle::save(&self.app_data, name, &record)?;
        let parked = result?;
        let tools = listed.map(|tools| tools.len()).unwrap_or(0);
        Ok(Json::object(vec![
            ("name", Json::string(name)),
            (
                "state",
                Json::string(lifecycle::state(&config, &record, true).as_str()),
            ),
            ("tools", Json::from(tools)),
            (
                "parked",
                Json::Array(parked.iter().map(Json::string).collect()),
            ),
            ("checked_at", Json::from(record.checked_at.clone())),
        ]))
    }

    /// The user's decision on a parked or listed tool: `accept` its current
    /// schema, keep it `park`ed, or switch it `off`.
    pub fn review_tool(&self, name: &str, tool: &str, decision: &str) -> Result<Json, String> {
        let mut record = lifecycle::load(&self.app_data, name)?;
        match decision {
            "accept" => {
                let listed = self.list_tools(name)?;
                let current = listed
                    .iter()
                    .find(|item| item.name == tool)
                    .ok_or_else(|| format!("MCP server {name} does not list {tool}"))?;
                lifecycle::accept_tool(&mut record, current);
            }
            "park" => {
                record.parked.insert(tool.to_string());
            }
            "off" => {
                record.tools_off.insert(tool.to_string());
            }
            other => return Err(format!("decision must be accept, park or off, not {other}")),
        }
        lifecycle::save(&self.app_data, name, &record)?;
        Ok(Json::object(vec![
            ("name", Json::string(name)),
            ("tool", Json::string(tool)),
            ("decision", Json::string(decision)),
        ]))
    }

    /// Switch a server off (closing it) or back on.
    pub fn set_disabled(&self, name: &str, disabled: bool) -> Result<Json, String> {
        load_server(&self.app_data, name)?.ok_or_else(|| format!("unknown MCP server {name}"))?;
        let mut record = lifecycle::load(&self.app_data, name)?;
        record.disabled = disabled;
        lifecycle::save(&self.app_data, name, &record)?;
        if disabled {
            self.close_server(name)?;
        }
        Ok(Json::object(vec![
            ("name", Json::string(name)),
            ("disabled", Json::from(disabled)),
        ]))
    }
}
