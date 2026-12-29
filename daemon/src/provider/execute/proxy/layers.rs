//! Hutch's own prompt layers for a proxied agent call: the agent's persona,
//! its memory (never for a private run) and its skills. ZeroClaw builds the
//! system prompt from its own workspace files; these layers are Hutch's
//! configuration and must reach the model too, in a stable order so the
//! provider prefix stays cacheable.

use crate::json::Json;
use crate::provider::RouterError;

use super::super::Router;

impl Router {
    /// Prepends one system message carrying Hutch's persona, memory and
    /// skills to the request ZeroClaw sent. A private run never carries
    /// memory. Returns the body unchanged when there is nothing to add or no
    /// messages array to add it to.
    pub(super) fn with_hutch_layers(
        &self,
        bot_id: &str,
        body: &Json,
        private: bool,
    ) -> Result<Json, RouterError> {
        let Some(object) = body.as_object() else {
            return Ok(body.clone());
        };
        let Some(messages) = object
            .iter()
            .find(|(key, _)| key == "messages")
            .and_then(|(_, value)| value.as_array())
        else {
            return Ok(body.clone());
        };
        let Some(text) = self.layer_text(bot_id, private)? else {
            return Ok(body.clone());
        };
        let layered = merge_system(messages, &text);
        let mut entries = object.to_vec();
        if let Some(entry) = entries.iter_mut().find(|(key, _)| key == "messages") {
            entry.1 = Json::Array(layered);
        }
        Ok(Json::Object(entries))
    }

    fn layer_text(&self, bot_id: &str, private: bool) -> Result<Option<String>, RouterError> {
        let mut sections: Vec<(&str, String)> = Vec::new();
        if let Some(bot) =
            crate::bots::config::load_optional(&self.app_data, bot_id).map_err(RouterError::new)?
            && !bot.persona.trim().is_empty()
        {
            sections.push(("system", bot.persona));
        }
        if !private {
            let memory =
                crate::bots::memory::load(&self.app_data, bot_id).map_err(RouterError::new)?;
            if !memory.trim().is_empty() {
                sections.push(("memory", memory));
            }
        }
        let skills = crate::skills::layer_for_bot(&self.app_data, &self.store, bot_id)
            .map_err(RouterError::new)?;
        if !skills.trim().is_empty() {
            sections.push(("skills", skills));
        }
        if sections.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            sections
                .iter()
                .map(|(name, content)| format!("[{name}]\n{content}"))
                .collect::<Vec<_>>()
                .join("\n\n"),
        ))
    }
}

fn merge_system(messages: &[Json], text: &str) -> Vec<Json> {
    let mut layered = messages.to_vec();
    if let Some(index) = layered
        .iter()
        .position(|message| message.get("role").and_then(Json::as_str) == Some("system"))
    {
        let message = &layered[index];
        let content = merged_content(message.get("content"), text);
        let mut entries = message
            .as_object()
            .map(<[(String, Json)]>::to_vec)
            .unwrap_or_default();
        if let Some(entry) = entries.iter_mut().find(|(key, _)| key == "content") {
            entry.1 = content;
        } else {
            entries.push(("content".to_string(), content));
        }
        layered[index] = Json::Object(entries);
    } else {
        layered.insert(
            0,
            Json::object(vec![
                ("role", Json::string("system")),
                ("content", Json::string(text)),
            ]),
        );
    }
    layered
}

fn merged_content(existing: Option<&Json>, text: &str) -> Json {
    match existing {
        Some(Json::String(current)) => Json::string(format!("{text}\n\n{current}")),
        Some(Json::Array(items)) => {
            let mut blocks = vec![Json::object(vec![
                ("type", Json::string("text")),
                ("text", Json::string(text)),
            ])];
            blocks.extend(items.iter().cloned());
            Json::Array(blocks)
        }
        _ => Json::string(text),
    }
}
