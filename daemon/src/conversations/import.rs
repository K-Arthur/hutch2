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
                match self.import_runs(&existing.id, chat) {
                    Ok(true) => report.imported.push((chat.id.clone(), existing.id)),
                    Ok(false) => report.already.push((chat.id.clone(), existing.id)),
                    Err(error) if error.status < 500 => {
                        report.skipped.push((chat.id.clone(), error.message))
                    }
                    Err(error) => return Err(error),
                }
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
        self.import_runs(&meta.id, chat)?;
        Ok(meta.id)
    }

    /// Imports the runs a chat still lacks. Returns true when at least one
    /// message was added, so a retry after a partial import completes it
    /// instead of reporting it as already done.
    fn import_runs(&self, id: &str, chat: &ImportChat) -> Result<bool, ConversationError> {
        let mut added = false;
        for run_id in &chat.run_ids {
            if self.import_run(id, &chat.agent_id, run_id)? {
                added = true;
            }
        }
        Ok(added)
    }

    /// The run's prompt and final text as two messages. A run that is not in
    /// the transcript, belongs to another agent or never ended adds nothing.
    fn import_run(
        &self,
        id: &str,
        agent_id: &str,
        run_id: &str,
    ) -> Result<bool, ConversationError> {
        let existing = self
            .store
            .conversation_events(id, 0, usize::MAX)
            .map_err(super::ops::store_error)?;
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
            return Ok(false);
        };
        if payload_text(started, "bot_id") != agent_id {
            return Ok(false);
        }
        let (user_id, mut added) = self.imported_user(id, run_id, started, &existing)?;
        if let Some(ended) = find("run.ended")
            && self.imported_agent(id, agent_id, run_id, ended, &existing, &user_id)?
        {
            added = true;
        }
        Ok(added)
    }

    fn imported_user(
        &self,
        id: &str,
        run_id: &str,
        started: &Json,
        existing: &[Json],
    ) -> Result<(String, bool), ConversationError> {
        if let Some(message_id) = imported_user_id(existing, run_id) {
            return Ok((message_id, false));
        }
        let message_id = self.mint("msg");
        self.post_imported(
            id,
            &occurred_at(started),
            &message_id,
            ("user", None),
            &payload_text(started, "prompt"),
            None,
            run_id,
        )?;
        Ok((message_id, true))
    }

    fn imported_agent(
        &self,
        id: &str,
        agent_id: &str,
        run_id: &str,
        ended: &Json,
        existing: &[Json],
        user_id: &str,
    ) -> Result<bool, ConversationError> {
        let reply = payload_text(ended, "content");
        if reply.trim().is_empty() || has_agent_message(existing, run_id) {
            return Ok(false);
        }
        let agent_message = self.mint("msg");
        self.post_imported(
            id,
            &occurred_at(ended),
            &agent_message,
            ("agent", Some(agent_id)),
            &reply,
            Some(user_id),
            run_id,
        )?;
        Ok(true)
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

fn message_posted<'a>(record: &'a Json, run_id: &str, kind: &str) -> Option<&'a Json> {
    if record.get("type").and_then(Json::as_str) != Some("message.posted") {
        return None;
    }
    let payload = record.get("payload")?;
    if payload.get("run_id").and_then(Json::as_str) != Some(run_id) {
        return None;
    }
    let author = payload
        .get("author")
        .and_then(|author| author.get("kind"))
        .and_then(Json::as_str);
    (author == Some(kind)).then_some(payload)
}

fn imported_user_id(records: &[Json], run_id: &str) -> Option<String> {
    records
        .iter()
        .find_map(|record| message_posted(record, run_id, "user"))
        .and_then(|payload| payload.get("message_id"))
        .and_then(Json::as_str)
        .map(str::to_string)
}

fn has_agent_message(records: &[Json], run_id: &str) -> bool {
    records
        .iter()
        .any(|record| message_posted(record, run_id, "agent").is_some())
}

fn payload_text(record: &Json, key: &str) -> String {
    record
        .get("payload")
        .and_then(|payload| payload.get(key))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn occurred_at(record: &Json) -> String {
    record
        .get("occurred_at")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}
