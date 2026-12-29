//! Append and read entry points for the C3 1.6 agent and conversation
//! records. The store assigns `conv_seq` under its append lock, so two
//! writers can never hand out the same sequence in one conversation.

use crate::json::Json;

use super::index;
use super::record::{EventType, RecordDraft, Source};
use super::{ConversationMeta, Store, StoreError};

impl Store {
    /// Appends one conversation record. `conversation.created` must name a
    /// new id; every other type must name an existing one. The payload gets
    /// `conversation_id` and the next `conv_seq` in front of `entries`.
    pub fn append_conversation(
        &self,
        event_type: EventType,
        conversation_id: &str,
        occurred_at: &str,
        source: &str,
        entries: Vec<(&str, Json)>,
    ) -> Result<Json, StoreError> {
        if !event_type.is_conversation_family() || event_type.as_str().starts_with("agent.") {
            return Err(StoreError::Invalid(format!(
                "{} is not a conversation record",
                event_type.as_str()
            )));
        }
        let record = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            let created = event_type == EventType::ConversationCreated;
            let seq = match (created, inner.conversations.next_seq(conversation_id)) {
                (true, None) => 1,
                (true, Some(_)) => {
                    return Err(StoreError::Invalid(format!(
                        "conversation {conversation_id} already exists"
                    )));
                }
                (false, Some(seq)) => seq,
                (false, None) => {
                    return Err(StoreError::Invalid(format!(
                        "conversation {conversation_id} does not exist"
                    )));
                }
            };
            let mut payload = vec![
                ("conversation_id", Json::string(conversation_id)),
                ("conv_seq", Json::from(seq)),
            ];
            payload.extend(entries);
            let draft = RecordDraft::store_scoped(
                event_type,
                occurred_at,
                Source::hutch(source),
                Json::object(payload),
            );
            index::append_locked(&mut inner, draft)?
        };
        self.notify_append(&record);
        Ok(record)
    }

    /// Appends one `agent.*` record.
    pub fn append_agent(
        &self,
        event_type: EventType,
        agent_id: &str,
        occurred_at: &str,
        entries: Vec<(&str, Json)>,
    ) -> Result<Json, StoreError> {
        if !event_type.as_str().starts_with("agent.") {
            return Err(StoreError::Invalid(format!(
                "{} is not an agent record",
                event_type.as_str()
            )));
        }
        let mut payload = vec![("agent_id", Json::string(agent_id))];
        payload.extend(entries);
        self.append(RecordDraft::store_scoped(
            event_type,
            occurred_at,
            Source::hutch("hutch:agents"),
            Json::object(payload),
        ))
    }

    /// A store-scoped `bot.*` record for one installed bot package.
    pub fn append_bot_package(
        &self,
        event_type: EventType,
        occurred_at: &str,
        payload: Json,
    ) -> Result<Json, StoreError> {
        if !event_type.as_str().starts_with("bot.") {
            return Err(StoreError::Invalid(format!(
                "{} is not a bot package record",
                event_type.as_str()
            )));
        }
        self.append(RecordDraft::store_scoped(
            event_type,
            occurred_at,
            Source::hutch("hutch:bot-packages"),
            payload,
        ))
    }

    /// Every conversation, newest activity first.
    pub fn conversations(&self) -> Result<Vec<ConversationMeta>, StoreError> {
        let mut inner = self.lock();
        self.sync_tail(&mut inner)?;
        Ok(inner.conversations.list().into_iter().cloned().collect())
    }

    pub fn conversation(&self, id: &str) -> Result<Option<ConversationMeta>, StoreError> {
        let mut inner = self.lock();
        self.sync_tail(&mut inner)?;
        Ok(inner.conversations.get(id).cloned())
    }

    /// The conversation whose origin carries `key`, such as
    /// `chan:telegram:<account>:<peer>` or `routine:<agent>`.
    pub fn conversation_by_key(&self, key: &str) -> Result<Option<ConversationMeta>, StoreError> {
        let mut inner = self.lock();
        self.sync_tail(&mut inner)?;
        Ok(inner.conversations.by_key(key).cloned())
    }

    /// Conversation records with `conv_seq` above `after`, oldest first.
    pub fn conversation_events(
        &self,
        id: &str,
        after: u64,
        limit: usize,
    ) -> Result<Vec<Json>, StoreError> {
        let mut inner = self.lock();
        self.sync_tail(&mut inner)?;
        Ok(inner.conversations.events_after(id, after, limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::Json;

    fn store() -> (std::path::PathBuf, Store) {
        let dir = std::env::temp_dir().join(format!(
            "hutch-conversations-{}-{}-{}",
            std::process::id(),
            crate::time::unix_millis(),
            std::thread::current()
                .name()
                .unwrap_or("t")
                .replace("::", "-")
        ));
        std::fs::create_dir_all(&dir).expect("dir");
        let store = Store::open(dir.join("transcript.jsonl")).expect("open");
        (dir, store)
    }

    fn create(store: &Store, id: &str, key: Option<&str>) {
        let origin = match key {
            Some(key) => Json::object(vec![("key", Json::string(key))]),
            None => Json::Null,
        };
        store
            .append_conversation(
                EventType::ConversationCreated,
                id,
                "2026-12-27T00:00:00Z",
                "hutch:conversations",
                vec![
                    ("kind", Json::string("dm")),
                    ("title", Json::string("Chat")),
                    ("lead_agent_id", Json::string("default")),
                    ("mention_rule", Json::string("lead")),
                    ("parent_id", Json::Null),
                    ("origin", origin),
                ],
            )
            .expect("create");
    }

    fn post(store: &Store, id: &str, message: &str) -> Json {
        store
            .append_conversation(
                EventType::MessagePosted,
                id,
                "2026-12-27T00:00:01Z",
                "hutch:conversations",
                vec![
                    ("message_id", Json::string(message)),
                    (
                        "author",
                        Json::object(vec![("kind", Json::string("user")), ("id", Json::Null)]),
                    ),
                    (
                        "content",
                        Json::Array(vec![Json::object(vec![
                            ("type", Json::string("text")),
                            ("text", Json::string("hi")),
                        ])]),
                    ),
                    ("mentions", Json::Array(Vec::new())),
                    ("in_reply_to", Json::Null),
                    ("run_id", Json::Null),
                ],
            )
            .expect("post")
    }

    fn seq_of(record: &Json) -> Option<u64> {
        record
            .get("payload")
            .and_then(|payload| payload.get("conv_seq"))
            .and_then(Json::as_u64)
    }

    #[test]
    fn sequences_are_per_conversation_and_survive_reopen() {
        let (dir, store) = store();
        create(&store, "conv-a", None);
        create(&store, "conv-b", Some("routine:mail"));
        post(&store, "conv-a", "msg-1");
        let second = post(&store, "conv-a", "msg-2");
        let other = post(&store, "conv-b", "msg-3");
        assert_eq!(seq_of(&second), Some(3));
        assert_eq!(seq_of(&other), Some(2));
        drop(store);
        let reopened = Store::open(dir.join("transcript.jsonl")).expect("reopen");
        let meta = reopened
            .conversation("conv-a")
            .expect("read")
            .expect("meta");
        assert_eq!(meta.message_count, 2);
        assert_eq!(meta.last_seq, 3);
        let keyed = reopened.conversation_by_key("routine:mail").expect("read");
        assert_eq!(keyed.map(|meta| meta.id), Some("conv-b".to_string()));
        let after = reopened
            .conversation_events("conv-a", 1, 10)
            .expect("events");
        assert_eq!(after.len(), 2);
        let next = post(&reopened, "conv-a", "msg-4");
        assert_eq!(seq_of(&next), Some(4));
    }

    #[test]
    fn refuses_unknown_or_duplicate_conversations() {
        let (_dir, store) = store();
        create(&store, "conv-a", None);
        let duplicate = store.append_conversation(
            EventType::ConversationCreated,
            "conv-a",
            "2026-12-27T00:00:00Z",
            "hutch:conversations",
            Vec::new(),
        );
        assert!(duplicate.is_err());
        let unknown = store.append_conversation(
            EventType::ConversationArchived,
            "conv-missing",
            "2026-12-27T00:00:00Z",
            "hutch:conversations",
            vec![("archived", Json::from(true))],
        );
        assert!(unknown.is_err());
    }
}
