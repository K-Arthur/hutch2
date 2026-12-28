//! One-time import of chats the clients kept on their own before the daemon
//! had conversations: the desktop's `chats.json` and the TUI's run-derived
//! chats. Each chat becomes a direct conversation keyed by its source and
//! id, so importing again changes nothing. Messages are rebuilt from the
//! chat's runs as stored: the prompt as the user's message and the run's
//! final text as the agent's, with the run's own times.

use crate::json::Json;
use crate::store::EventType;

use super::ops::{CreateRequest, text_content};
use super::{ConversationError, Conversations};

/// Chats one import may carry.
pub const MAX_IMPORT_CHATS: usize = 500;
/// Runs one imported chat may carry.
pub const MAX_IMPORT_RUNS: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportChat {
    pub id: String,
    pub title: String,
    pub agent_id: String,
    pub run_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub imported: Vec<(String, String)>,
    pub already: Vec<(String, String)>,
    pub skipped: Vec<(String, String)>,
}

impl Conversations {
    pub fn import(
        &self,
        source: &str,
        chats: &[ImportChat],
    ) -> Result<ImportReport, ConversationError> {
        if !matches!(source, "desktop" | "tui") {
            return Err(ConversationError::new(
                400,
                "invalid_source",
                "source must be desktop or tui",
            ));
        }
        if chats.len() > MAX_IMPORT_CHATS {
            return Err(ConversationError::new(
                413,
                "import_too_large",
                format!("an import carries at most {MAX_IMPORT_CHATS} chats"),
            ));
        }
        let mut report = ImportReport::default();
        for chat in chats {
            let key = format!("import:{source}:{}", chat.id);
            if let Some(existing) = self
                .store
                .conversation_by_key(&key)
                .map_err(super::ops::store_error)?
            {
                report.already.push((chat.id.clone(), existing.id));
                continue;
            }
            if chat.run_ids.len() > MAX_IMPORT_RUNS {
                report
                    .skipped
                    .push((chat.id.clone(), "too many runs".to_string()));
                continue;
            }
            match self.import_chat(chat, key) {
                Ok(id) => report.imported.push((chat.id.clone(), id)),
                Err(error) if error.status < 500 => {
                    report.skipped.push((chat.id.clone(), error.message))
                }
                Err(error) => return Err(error),
            }
        }
        Ok(report)
    }

    fn import_chat(&self, chat: &ImportChat, key: String) -> Result<String, ConversationError> {
        let meta = self.create(CreateRequest {
            kind: "dm".to_string(),
            agent_id: chat.agent_id.clone(),
            title: Some(chat.title.clone()),
            key: Some(key),
            peer: None,
            members: Vec::new(),
            mention_rule: None,
        })?;
        for run_id in &chat.run_ids {
            self.import_run(&meta.id, &chat.agent_id, run_id)?;
        }
        Ok(meta.id)
    }

    /// The run's prompt and final text as two messages. A run that is not in
    /// the transcript, belongs to another agent or never ended adds nothing.
    fn import_run(&self, id: &str, agent_id: &str, run_id: &str) -> Result<(), ConversationError> {
        let records = self
            .store
            .run_records(run_id)
            .map_err(super::ops::store_error)?;
        let find = |kind: &str| {
            records
                .iter()
                .find(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        };
        let Some(started) = find("run.started") else {
            return Ok(());
        };
        let payload = |record: &Json, key: &str| {
            record
                .get("payload")
                .and_then(|payload| payload.get(key))
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        };
        if payload(started, "bot_id") != agent_id {
            return Ok(());
        }
        let at = |record: &Json| {
            record
                .get("occurred_at")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        };
        let user_id = self.mint("msg");
        self.post_imported(
            id,
            &at(started),
            &user_id,
            ("user", None),
            &payload(started, "prompt"),
            None,
            run_id,
        )?;
        if let Some(ended) = find("run.ended") {
            let reply = payload(ended, "content");
            if !reply.trim().is_empty() {
                let agent_message = self.mint("msg");
                let author = ("agent", Some(agent_id));
                self.post_imported(
                    id,
                    &at(ended),
                    &agent_message,
                    author,
                    &reply,
                    Some(&user_id),
                    run_id,
                )?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn post_imported(
        &self,
        id: &str,
        occurred_at: &str,
        message_id: &str,
        (kind, author_id): (&str, Option<&str>),
        text: &str,
        in_reply_to: Option<&str>,
        run_id: &str,
    ) -> Result<(), ConversationError> {
        self.store
            .append_conversation(
                EventType::MessagePosted,
                id,
                occurred_at,
                super::SOURCE,
                vec![
                    ("message_id", Json::string(message_id)),
                    (
                        "author",
                        Json::object(vec![
                            ("kind", Json::string(kind)),
                            ("id", Json::from(author_id.map(str::to_string))),
                        ]),
                    ),
                    ("content", text_content(text)),
                    ("mentions", Json::Array(Vec::new())),
                    ("in_reply_to", Json::from(in_reply_to.map(str::to_string))),
                    ("run_id", Json::string(run_id)),
                    ("imported", Json::from(true)),
                ],
            )
            .map(|_| ())
            .map_err(super::ops::store_error)
    }
}
