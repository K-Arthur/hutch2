//! The channel's side of conversation turns: a turn becomes an ordinary run
//! started through `start_run_record`, so policy, ingest, the proxy and the
//! run routes see it like any other run, with the conversation's session.

use std::sync::{Arc, Weak};

use crate::conversations::{ConversationError, TurnRunner, TurnStart, TurnStarted};

use super::run::{ConversationTurn, RunRecordSpec, StartRequest, start_run_record};
use super::{ChannelState, lock};

pub(crate) struct ChannelRunner {
    pub state: Weak<ChannelState>,
}

impl ChannelRunner {
    fn state(&self) -> Result<Arc<ChannelState>, ConversationError> {
        self.state.upgrade().ok_or_else(|| {
            ConversationError::new(503, "engine_not_ready", "the channel is stopping")
        })
    }
}

impl TurnRunner for ChannelRunner {
    fn start(&self, turn: TurnStart) -> Result<TurnStarted, ConversationError> {
        let state = self.state()?;
        let extras = turn.extras;
        let request = StartRequest {
            prompt: &turn.prompt,
            bot_id: &turn.agent_id,
            origin_channel: extras.origin_channel.as_deref(),
            origin_ref: extras.origin_ref.clone(),
            channel_record: extras.channel_record.clone(),
            run_record: extras.run_record.map(|record| RunRecordSpec {
                source: record.source,
                reason: record.reason,
                raw: record.raw,
            }),
            private: None,
            persistent: Some(false),
            verification: None,
            conversation: Some(ConversationTurn {
                conversation_id: turn.conversation_id,
                known_session: turn.known_session,
                seed: turn.seed,
            }),
        };
        let run = start_run_record(&state, request)
            .map_err(|(status, code, message)| ConversationError::new(status, code, message))?;
        Ok(TurnStarted {
            run_id: run.run_id,
            session_id: run.session_id,
            opening: run.opening,
        })
    }

    fn cancel(&self, run_id: &str) -> Result<(), String> {
        let state = self.state().map_err(|error| error.message)?;
        let supervisor = lock(&state.supervisor);
        supervisor
            .cancel_run(run_id)
            .map_err(|error| error.to_string())
    }

    fn close_sessions(&self, conversation_id: &str) {
        if let Ok(state) = self.state() {
            lock(&state.supervisor).close_conversation_sessions(conversation_id);
        }
    }

    fn close_idle_sessions(&self) {
        if let Ok(state) = self.state() {
            lock(&state.supervisor).close_idle_sessions();
        }
    }
}
