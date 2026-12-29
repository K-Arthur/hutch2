//! Inbound ACP session update dispatch, usage and unmapped records.

use crate::json::Json;

use super::error::CodingError;
use super::events::TurnEvents;

impl TurnEvents {
    pub fn handle_update(&mut self, params: &Json) -> Result<(), CodingError> {
        let Some(update) = params.get("update") else {
            return Ok(());
        };
        let kind = update
            .get("sessionUpdate")
            .and_then(Json::as_str)
            .unwrap_or("");
        match kind {
            "agent_message_chunk" => self.message_chunk(update),
            "agent_thought_chunk" => {}
            "tool_call" => self.tool_call(update),
            "tool_call_update" => self.tool_update(update),
            "usage_update" => self.usage(update),
            "available_commands_update" => {
                self.append_unmapped(
                    "available_commands_update: engine capability advertisement",
                    Json::object(vec![
                        ("artifact_kind", Json::string("coding_commands")),
                        (
                            "commands",
                            Json::Array(
                                update
                                    .get("availableCommands")
                                    .and_then(Json::as_array)
                                    .map(|items| items.iter().take(120).cloned().collect())
                                    .unwrap_or_default(),
                            ),
                        ),
                    ]),
                );
            }
            "plan" => {
                self.append_unmapped(
                    "engine plan update",
                    Json::object(vec![
                        ("artifact_kind", Json::string("coding_plan")),
                        ("plan", update.clone()),
                    ]),
                );
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn usage(&mut self, update: &Json) {
        self.usage = Some(update.clone());
        self.append_unmapped(
            "usage_update: engine-reported context meter and cost; unverified",
            Json::object(vec![
                ("artifact_kind", Json::string("coding_usage")),
                ("usage", update.clone()),
            ]),
        );
    }

    pub(super) fn append_unmapped(&self, reason: &str, raw: Json) {
        if let Err(error) = self
            .store
            .append_unmapped(&self.run_id, "hutch:coding", reason, raw)
        {
            eprintln!("hutch coding: cannot store coding record: {error}");
        }
    }
}
