//! The dispatcher: starts waiting turns when their agent is free, and turns
//! each finished run into the agent's reply and a `turn.ended` record.
//!
//! It runs on its own thread and sleeps until something changes: a message
//! is posted, a run ends (a store listener wakes it), or a waiting turn hit
//! an engine that is still starting. A turn's run is found finished by
//! reading its `run.ended` record, so a run that ends before the dispatcher
//! has recorded `turn.started` is still answered.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::json::Json;
use crate::store::EventType;

use super::ops::text_content;
use super::queue::{ActiveTurn, QueuedTurn};
use super::{ConversationError, Conversations, TurnRunner, TurnStart, TurnStarted, lock};

/// How long a turn waits before retrying an engine that is not ready.
const RETRY: Duration = Duration::from_secs(2);
/// How often idle engine sessions are checked for closing, so a session
/// idle for 15 minutes closes within 20. Nothing else runs on this timer.
const IDLE_CHECK: Duration = Duration::from_secs(5 * 60);
/// Earlier messages sent along when a conversation needs a new session.
const SEED_MESSAGES: usize = 6;

/// What became of a turn the dispatcher tried to start.
pub(super) enum Launch {
    Started(String),
    Waiting { engine_not_ready: bool },
    Ended(String),
}

impl Conversations {
    pub(crate) fn wake(&self) {
        *lock(&self.wake) = true;
        self.signal.notify_all();
    }

    /// Connects the runner and starts the dispatcher. Turns left waiting by
    /// an earlier daemon are ended first: their requests did not survive.
    pub fn start(self: &Arc<Self>, runner: Arc<dyn TurnRunner>) -> Result<JoinHandle<()>, String> {
        if self.runner.set(runner).is_err() {
            return Err("the conversation dispatcher is already running".to_string());
        }
        self.recover().map_err(|error| error.message)?;
        let weak = Arc::downgrade(self);
        self.store.on_append(Arc::new(move |record| {
            if record.get("type").and_then(Json::as_str) == Some("run.ended")
                && let Some(conversations) = weak.upgrade()
            {
                conversations.wake();
            }
        }));
        let conversations = Arc::clone(self);
        thread::Builder::new()
            .name("hutch-conversations".to_string())
            .spawn(move || conversations.run_loop())
            .map_err(|error| error.to_string())
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.wake();
    }

    fn run_loop(self: Arc<Self>) {
        let mut retry = false;
        while !self.stop.load(Ordering::SeqCst) {
            self.sleep(if retry { RETRY } else { IDLE_CHECK });
            if self.stop.load(Ordering::SeqCst) {
                return;
            }
            self.settle_finished();
            retry = self.dispatch();
            if let Some(runner) = self.runner.get() {
                runner.close_idle_sessions();
            }
        }
    }

    fn sleep(&self, timeout: Duration) {
        let mut woken = lock(&self.wake);
        if !*woken {
            woken = match self.signal.wait_timeout(woken, timeout) {
                Ok((guard, _)) => guard,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
        *woken = false;
    }

    /// Starts every waiting turn whose agent is free. Returns true when a
    /// turn is waiting on an engine that may become ready without an event.
    pub(super) fn dispatch(&self) -> bool {
        let Some(runner) = self.runner.get().cloned() else {
            return false;
        };
        let mut skip = Vec::new();
        let mut retry = false;
        loop {
            let Some(turn) = lock(&self.queue).next_ready(&skip) else {
                return retry;
            };
            let turn_id = turn.turn_id.clone();
            if let Launch::Waiting { engine_not_ready } = self.launch(&runner, turn) {
                retry |= engine_not_ready;
                skip.push(turn_id);
            }
        }
    }

    /// Starts one turn already taken off the queue.
    pub(super) fn launch(&self, runner: &Arc<dyn TurnRunner>, turn: QueuedTurn) -> Launch {
        match self.start_turn(runner.as_ref(), &turn) {
            Ok(started) => {
                let run_id = started.run_id.clone();
                if lock(&self.queue).started(turn, started.run_id)
                    && let Err(error) = runner.cancel(&run_id)
                {
                    eprintln!("hutch conversations: cannot cancel {run_id}: {error}");
                }
                self.settle_finished();
                Launch::Started(run_id)
            }
            Err(error) if error.is_retryable() => {
                if !lock(&self.queue).restore(turn.clone()) {
                    let cancelled =
                        ConversationError::new(409, "cancelled", "cancelled before it started");
                    self.refuse(&turn, &cancelled);
                    return Launch::Ended(cancelled.message);
                }
                Launch::Waiting {
                    engine_not_ready: error.code == "engine_not_ready",
                }
            }
            Err(error) => {
                lock(&self.queue).abandon(&turn);
                self.refuse(&turn, &error);
                Launch::Ended(error.message)
            }
        }
    }

    fn start_turn(
        &self,
        runner: &dyn TurnRunner,
        turn: &QueuedTurn,
    ) -> Result<TurnStarted, ConversationError> {
        let meta = self.get(&turn.conversation_id)?;
        if meta.archived {
            return Err(ConversationError::new(
                409,
                "conversation_archived",
                "archived",
            ));
        }
        if turn
            .deadline
            .as_deref()
            .is_some_and(|deadline| deadline < crate::time::now_rfc3339().as_str())
        {
            return Err(ConversationError::new(
                408,
                "turn_expired",
                "the turn's deadline passed",
            ));
        }
        let known = meta
            .sessions
            .get(&turn.agent_id)
            .and_then(|session| session.acp_session_id.clone());
        let started = runner.start(TurnStart {
            agent_id: turn.agent_id.clone(),
            prompt: turn.prompt.clone(),
            conversation_id: turn.conversation_id.clone(),
            known_session: known,
            seed: self.seed(&turn.conversation_id, &turn.message_id)?,
            extras: turn.extras.clone(),
        })?;
        self.record_started(turn, &started)?;
        Ok(started)
    }

    fn record_started(
        &self,
        turn: &QueuedTurn,
        started: &TurnStarted,
    ) -> Result<(), ConversationError> {
        if let Some(opening) = &started.opening {
            if let Some(reason) = &opening.lost {
                self.append(
                    EventType::SessionLost,
                    &turn.conversation_id,
                    vec![
                        ("agent_id", Json::string(&turn.agent_id)),
                        ("acp_session_id", Json::Null),
                        ("reason", Json::string(reason)),
                    ],
                )?;
            }
            let event = match opening.method {
                "load" => Some(EventType::SessionReopened),
                "new" => Some(EventType::SessionOpened),
                _ => None,
            };
            if let Some(event) = event {
                self.append(
                    event,
                    &turn.conversation_id,
                    vec![
                        ("agent_id", Json::string(&turn.agent_id)),
                        ("acp_session_id", Json::from(started.session_id.clone())),
                        ("method", Json::string(opening.method)),
                        ("replayed", Json::from(opening.replayed)),
                    ],
                )?;
            }
        }
        self.append(
            EventType::TurnStarted,
            &turn.conversation_id,
            vec![
                ("turn_id", Json::string(&turn.turn_id)),
                ("agent_id", Json::string(&turn.agent_id)),
                ("run_id", Json::string(&started.run_id)),
            ],
        )
        .map(|_| ())
    }

    fn refuse(&self, turn: &QueuedTurn, error: &ConversationError) {
        let reason = if error.code == "turn_expired" {
            "expired"
        } else {
            "refused"
        };
        let detail = format!("{}: {}", error.code, error.message);
        if let Err(stored) = self.end_turn(turn, None, reason, Some(&detail)) {
            eprintln!(
                "hutch conversations: cannot end turn {}: {}",
                turn.turn_id, stored.message
            );
        }
    }

    /// Ends every active turn whose run has a `run.ended` record.
    pub(crate) fn settle_finished(&self) {
        let active = lock(&self.queue).active();
        for turn in active {
            match self.ended_record(&turn.run_id) {
                Ok(Some(ended)) => {
                    if lock(&self.queue).finish(&turn.run_id).is_some()
                        && let Err(error) = self.answer(&turn, &ended)
                    {
                        eprintln!(
                            "hutch conversations: cannot record reply: {}",
                            error.message
                        );
                    }
                }
                Ok(None) => {}
                Err(error) => eprintln!("hutch conversations: {}", error.message),
            }
        }
    }

    fn ended_record(&self, run_id: &str) -> Result<Option<Json>, ConversationError> {
        let records = self
            .store
            .run_records(run_id)
            .map_err(super::ops::store_error)?;
        Ok(records
            .into_iter()
            .rev()
            .find(|record| record.get("type").and_then(Json::as_str) == Some("run.ended"))
            .and_then(|record| record.get("payload").cloned()))
    }

    fn answer(&self, active: &ActiveTurn, ended: &Json) -> Result<(), ConversationError> {
        let turn = &active.turn;
        let content = ended.get("content").and_then(Json::as_str).unwrap_or("");
        if !content.trim().is_empty() {
            let message_id = self.mint("msg");
            self.append(
                EventType::MessagePosted,
                &turn.conversation_id,
                vec![
                    ("message_id", Json::string(&message_id)),
                    (
                        "author",
                        Json::object(vec![
                            ("kind", Json::string("agent")),
                            ("id", Json::string(&turn.agent_id)),
                        ]),
                    ),
                    ("content", text_content(content)),
                    ("mentions", Json::Array(Vec::new())),
                    ("in_reply_to", Json::string(&turn.message_id)),
                    ("run_id", Json::string(&active.run_id)),
                ],
            )?;
        }
        let stop_reason = match ended.get("stop_reason").and_then(Json::as_str) {
            Some("end_turn") => "end_turn",
            Some("cancelled") => "cancelled",
            _ => "error",
        };
        self.end_turn(turn, Some(&active.run_id), stop_reason, None)
    }

    /// The last few messages before `message_id`, as plain lines.
    fn seed(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<Option<String>, ConversationError> {
        let records = self
            .store
            .conversation_events(conversation_id, 0, usize::MAX)
            .map_err(super::ops::store_error)?;
        let lines: Vec<String> = records
            .iter()
            .filter(|record| record.get("type").and_then(Json::as_str) == Some("message.posted"))
            .filter_map(|record| record.get("payload"))
            .take_while(|payload| {
                payload.get("message_id").and_then(Json::as_str) != Some(message_id)
            })
            .filter_map(seed_line)
            .collect();
        if lines.is_empty() {
            return Ok(None);
        }
        let start = lines.len().saturating_sub(SEED_MESSAGES);
        Ok(Some(format!(
            "Earlier in this conversation:\n{}\n\nThe new message follows.\n\n",
            lines[start..].join("\n")
        )))
    }

    /// Turns a daemon left behind are ended: a waiting turn's request did not
    /// survive the restart, and a started one's run was interrupted.
    pub(super) fn recover(&self) -> Result<(), ConversationError> {
        let metas = self
            .store
            .conversations()
            .map_err(super::ops::store_error)?;
        for meta in metas {
            for open in meta.open_turns {
                let turn = QueuedTurn {
                    turn_id: open.turn_id,
                    conversation_id: meta.id.clone(),
                    agent_id: open.agent_id,
                    message_id: open.message_id,
                    prompt: String::new(),
                    deadline: open.deadline,
                    extras: Default::default(),
                };
                let (reason, detail) = match &open.run_id {
                    Some(_) => ("error", "the daemon restarted during the turn"),
                    None => ("dropped", "the daemon restarted before the turn started"),
                };
                self.end_turn(&turn, open.run_id.as_deref(), reason, Some(detail))?;
            }
        }
        Ok(())
    }
}

fn seed_line(payload: &Json) -> Option<String> {
    let author = payload.get("author")?;
    let who = match author.get("kind").and_then(Json::as_str)? {
        "agent" => format!(
            "Agent {}",
            author.get("id").and_then(Json::as_str).unwrap_or("")
        ),
        "peer" => "Peer".to_string(),
        "hutch" => "Hutch".to_string(),
        _ => "User".to_string(),
    };
    let text: String = payload
        .get("content")?
        .as_array()?
        .iter()
        .filter_map(|block| block.get("text").and_then(Json::as_str))
        .collect();
    Some(format!("{who}: {text}"))
}
