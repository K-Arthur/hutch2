use std::sync::{Arc, Mutex};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, RunStart, Source, Store};

use super::ops::{CreateRequest, PostRequest};
use super::{ConversationError, Conversations, TurnRunner, TurnStart, TurnStarted};

type Started = (String, String, Option<String>, Option<String>);

#[derive(Default)]
pub(super) struct FakeRunner {
    store: Mutex<Option<Arc<Store>>>,
    pub(super) started: Mutex<Vec<Started>>,
    /// Each started turn's prompt and run origin.
    pub(super) prompts: Mutex<Vec<(String, Option<String>)>>,
    cancelled: Mutex<Vec<String>>,
    refuse: Mutex<Option<&'static str>>,
    closed: Mutex<Vec<String>>,
}

impl TurnRunner for FakeRunner {
    fn start(&self, turn: TurnStart) -> Result<TurnStarted, ConversationError> {
        if let Some(code) = *self.refuse.lock().expect("refuse") {
            return Err(ConversationError::new(409, code, "refused"));
        }
        let mut started = self.started.lock().expect("started");
        let run_id = format!("run-{}", started.len() + 1);
        let store = self
            .store
            .lock()
            .expect("store")
            .clone()
            .expect("store set");
        store
            .start_run(RunStart {
                run_id: run_id.clone(),
                session_id: Some("sess-1".to_string()),
                prompt: turn.prompt.clone(),
                bot_id: turn.agent_id.clone(),
                backend: "zeroclaw".to_string(),
                provider: "p".to_string(),
                model: "m".to_string(),
                routing_chain: Vec::new(),
                routing_index: 0,
                turn: 1,
                occurred_at: crate::time::now_rfc3339(),
            })
            .expect("run start");
        self.prompts
            .lock()
            .expect("prompts")
            .push((turn.prompt.clone(), turn.extras.origin_ref.clone()));
        started.push((run_id.clone(), turn.agent_id, turn.known_session, turn.seed));
        Ok(TurnStarted {
            run_id,
            session_id: Some("sess-1".to_string()),
            opening: Some(crate::supervisor::SessionOpening {
                method: if started.len() == 1 { "new" } else { "reuse" },
                replayed: 0,
                lost: None,
            }),
        })
    }

    fn cancel(&self, run_id: &str) -> Result<(), String> {
        self.cancelled
            .lock()
            .expect("cancelled")
            .push(run_id.to_string());
        Ok(())
    }

    fn close_sessions(&self, conversation_id: &str) {
        self.closed
            .lock()
            .expect("closed")
            .push(conversation_id.to_string());
    }

    fn close_idle_sessions(&self) {}
}

pub(super) struct Setup {
    pub(super) _dir: std::path::PathBuf,
    pub(super) store: Arc<Store>,
    pub(super) runner: Arc<FakeRunner>,
    pub(super) conversations: Arc<Conversations>,
}

pub(super) fn setup(name: &str) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "hutch-conv-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&dir).expect("dir");
    let store = Arc::new(Store::open(dir.join("events.jsonl")).expect("store"));
    let runner = Arc::new(FakeRunner::default());
    *runner.store.lock().expect("store") = Some(Arc::clone(&store));
    let conversations = Conversations::new(Arc::clone(&store), dir.clone());
    let as_runner: Arc<dyn TurnRunner> = runner.clone();
    assert!(conversations.runner.set(as_runner).is_ok());
    Setup {
        _dir: dir,
        store,
        runner,
        conversations,
    }
}

fn dm(setup: &Setup) -> String {
    setup
        .conversations
        .create(CreateRequest {
            kind: "dm".to_string(),
            agent_id: "default".to_string(),
            title: Some("Plans".to_string()),
            key: None,
            peer: None,
            members: Vec::new(),
            mention_rule: None,
        })
        .expect("create")
        .id
}

pub(super) fn user(text: &str) -> PostRequest {
    PostRequest {
        author_kind: "user",
        author_id: None,
        text: text.to_string(),
        prompt: None,
        in_reply_to: None,
        deadline: None,
        extras: Default::default(),
    }
}

pub(super) fn end(store: &Store, run_id: &str, content: &str) {
    end_with(store, run_id, "end_turn", content);
}

fn end_with(store: &Store, run_id: &str, stop_reason: &str, content: &str) {
    let now = crate::time::now_rfc3339();
    let payload = crate::store::payload::run_ended(
        stop_reason,
        content,
        1,
        true,
        &now,
        crate::store::CostSummary::unknown(),
    );
    store
        .append(RecordDraft::new(
            EventType::RunEnded,
            run_id,
            &now,
            Source::hutch("test"),
            payload,
        ))
        .expect("run ended");
}

pub(super) fn messages(setup: &Setup, id: &str) -> Vec<(String, String)> {
    setup
        .store
        .conversation_events(id, 0, 100)
        .expect("events")
        .iter()
        .filter_map(super::message_json)
        .map(|message| {
            let kind = message
                .get("author")
                .and_then(|a| a.get("kind"))
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            (
                kind,
                message
                    .get("text")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect()
}

#[test]
fn a_message_is_answered_and_follow_ups_wait_for_the_agent() {
    let setup = setup("answer");
    let id = dm(&setup);
    let first = setup.conversations.post(&id, user("one")).expect("post");
    assert_eq!(first.turns.len(), 1);
    setup.conversations.post(&id, user("two")).expect("post");
    setup.conversations.dispatch();
    assert_eq!(
        setup.runner.started.lock().expect("started").len(),
        1,
        "one turn per agent"
    );
    end(&setup.store, "run-1", "first answer");
    setup.conversations.settle_finished();
    setup.conversations.dispatch();
    let started = setup.runner.started.lock().expect("started").clone();
    assert_eq!(started.len(), 2);
    assert_eq!(
        started[1].2.as_deref(),
        Some("sess-1"),
        "the second turn reuses the session"
    );
    end(&setup.store, "run-2", "second answer");
    setup.conversations.settle_finished();
    assert_eq!(
        messages(&setup, &id),
        vec![
            ("user".to_string(), "one".to_string()),
            ("user".to_string(), "two".to_string()),
            ("agent".to_string(), "first answer".to_string()),
            ("agent".to_string(), "second answer".to_string()),
        ]
    );
    let meta = setup.conversations.get(&id).expect("meta");
    assert!(meta.open_turns.is_empty());
}

#[test]
fn a_turn_waits_out_a_busy_agent_and_a_refusal_ends_it() {
    let setup = setup("refuse");
    let id = dm(&setup);
    setup.conversations.post(&id, user("one")).expect("post");
    *setup.runner.refuse.lock().expect("refuse") = Some("agent_busy");
    setup.conversations.dispatch();
    assert_eq!(
        setup.conversations.get(&id).expect("meta").open_turns.len(),
        1
    );
    *setup.runner.refuse.lock().expect("refuse") = Some("unknown_bot");
    setup.conversations.dispatch();
    let records = setup
        .store
        .conversation_events(&id, 0, 100)
        .expect("events");
    let ended = records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("turn.ended"))
        .expect("turn ended");
    assert_eq!(
        ended
            .get("payload")
            .and_then(|p| p.get("stop_reason"))
            .and_then(Json::as_str),
        Some("refused")
    );
}

#[test]
fn the_queue_holds_twenty_messages_per_agent() {
    let setup = setup("full");
    let id = dm(&setup);
    for index in 0..super::MAX_QUEUED {
        setup
            .conversations
            .post(&id, user(&format!("m{index}")))
            .expect("post");
    }
    let refused = setup
        .conversations
        .post(&id, user("one more"))
        .expect_err("full");
    assert_eq!((refused.status, refused.code), (429, "queue_full"));
}

#[test]
fn archiving_cancels_running_turns_and_drops_waiting_ones() {
    let setup = setup("archive");
    let id = dm(&setup);
    setup.conversations.post(&id, user("one")).expect("post");
    setup.conversations.post(&id, user("two")).expect("post");
    setup.conversations.dispatch();
    let meta = setup
        .conversations
        .set_archived(&id, true)
        .expect("archive");
    assert!(meta.archived);
    assert_eq!(
        setup.runner.cancelled.lock().expect("cancelled").clone(),
        vec!["run-1"]
    );
    assert_eq!(
        setup.runner.closed.lock().expect("closed").clone(),
        vec![id.clone()]
    );
    let refused = setup
        .conversations
        .post(&id, user("three"))
        .expect_err("archived");
    assert_eq!(refused.code, "conversation_archived");
    end(&setup.store, "run-1", "");
    setup.conversations.settle_finished();
    assert!(
        setup
            .conversations
            .get(&id)
            .expect("meta")
            .open_turns
            .is_empty()
    );
}

#[test]
fn a_restart_ends_turns_an_earlier_daemon_left_open() {
    let setup = setup("recover");
    let id = dm(&setup);
    setup.conversations.post(&id, user("one")).expect("post");
    let fresh = Conversations::new(Arc::clone(&setup.store), setup._dir.clone());
    fresh.recover().expect("recover");
    let meta = fresh.get(&id).expect("meta");
    assert!(meta.open_turns.is_empty());
}

#[test]
fn a_peer_posts_only_into_its_own_conversation() {
    let setup = setup("peer");
    let id = dm(&setup);
    let mut request = user("hello");
    request.author_kind = "peer";
    request.author_id = Some("telegram:1:2".to_string());
    let refused = setup
        .conversations
        .post(&id, request)
        .expect_err("not a member");
    assert_eq!(refused.code, "peer_not_member");
}

#[test]
fn a_cancelled_turn_does_not_post_internal_cancel_text() {
    let setup = setup("cancel-content");
    let id = dm(&setup);
    setup.conversations.post(&id, user("one")).expect("post");
    setup.conversations.dispatch();
    end_with(
        &setup.store,
        "run-1",
        "cancelled",
        "[turn cancelled via client]",
    );
    setup.conversations.settle_finished();
    assert_eq!(
        messages(&setup, &id),
        vec![("user".to_string(), "one".to_string())]
    );
    let ended = setup
        .store
        .conversation_events(&id, 0, 100)
        .expect("events")
        .into_iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("turn.ended"))
        .expect("turn ended");
    assert_eq!(
        ended
            .get("payload")
            .and_then(|payload| payload.get("stop_reason"))
            .and_then(Json::as_str),
        Some("cancelled")
    );
}

#[test]
fn a_conversation_title_is_bounded() {
    let setup = setup("title-bound");
    let error = setup
        .conversations
        .create(CreateRequest {
            kind: "dm".to_string(),
            agent_id: "default".to_string(),
            title: Some("x".repeat(201)),
            key: None,
            peer: None,
            members: Vec::new(),
            mention_rule: None,
        })
        .expect_err("long title");
    assert_eq!((error.status, error.code), (400, "invalid_title"));
}
