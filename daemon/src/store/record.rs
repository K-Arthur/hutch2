use crate::json::Json;

use super::SCHEMA_VERSION;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventType {
    RunStarted,
    ToolProposed,
    ApprovalRequested,
    ApprovalDecided,
    ToolExecuted,
    ReceiptStored,
    BudgetTick,
    RunEnded,
    RunInterrupted,
    PolicyDecision,
    ApprovalExpired,
    ApprovalWithdrawn,
    StandingRule,
    RoutingDecision,
    RoutingFallback,
    RoutingFallbackServed,
    CacheMeasurement,
    ContextCondense,
    Pairing,
    DiffArtifact,
    PersistentStep,
    VerificationCheck,
    AgentCreated,
    AgentUpdated,
    AgentArchived,
    AgentCloned,
    ConversationCreated,
    ConversationUpdated,
    ConversationArchived,
    ParticipantJoined,
    ParticipantLeft,
    MessagePosted,
    TurnQueued,
    TurnStarted,
    TurnEnded,
    SessionOpened,
    SessionReopened,
    SessionLost,
    DelegationStarted,
    DelegationEnded,
    BotInstalled,
    BotUpdated,
    BotRemoved,
}

impl EventType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RunStarted => "run.started",
            Self::ToolProposed => "tool.proposed",
            Self::ApprovalRequested => "approval.requested",
            Self::ApprovalDecided => "approval.decided",
            Self::ToolExecuted => "tool.executed",
            Self::ReceiptStored => "receipt.stored",
            Self::BudgetTick => "budget.tick",
            Self::RunEnded => "run.ended",
            Self::RunInterrupted => "run.interrupted",
            Self::PolicyDecision => "policy.decision",
            Self::ApprovalExpired => "approval.expired",
            Self::ApprovalWithdrawn => "approval.withdrawn",
            Self::StandingRule => "standing_rule",
            Self::RoutingDecision => "routing.decision",
            Self::RoutingFallback => "routing.fallback",
            Self::RoutingFallbackServed => "routing.fallback_served",
            Self::CacheMeasurement => "cache.measurement",
            Self::ContextCondense => "context.condense",
            Self::Pairing => "pairing",
            Self::DiffArtifact => "diff.artifact",
            Self::PersistentStep => "persistent.step",
            Self::VerificationCheck => "verification.check",
            Self::AgentCreated => "agent.created",
            Self::AgentUpdated => "agent.updated",
            Self::AgentArchived => "agent.archived",
            Self::AgentCloned => "agent.cloned",
            Self::ConversationCreated => "conversation.created",
            Self::ConversationUpdated => "conversation.updated",
            Self::ConversationArchived => "conversation.archived",
            Self::ParticipantJoined => "participant.joined",
            Self::ParticipantLeft => "participant.left",
            Self::MessagePosted => "message.posted",
            Self::TurnQueued => "turn.queued",
            Self::TurnStarted => "turn.started",
            Self::TurnEnded => "turn.ended",
            Self::SessionOpened => "session.opened",
            Self::SessionReopened => "session.reopened",
            Self::SessionLost => "session.lost",
            Self::DelegationStarted => "delegation.started",
            Self::DelegationEnded => "delegation.ended",
            Self::BotInstalled => "bot.installed",
            Self::BotUpdated => "bot.updated",
            Self::BotRemoved => "bot.removed",
        }
    }

    pub fn is_store_scoped(self) -> bool {
        matches!(
            self,
            Self::StandingRule
                | Self::Pairing
                | Self::BotInstalled
                | Self::BotUpdated
                | Self::BotRemoved
        ) || self.is_conversation_family()
    }

    /// The C3 1.6 agent and conversation records, all store-scoped.
    pub fn is_conversation_family(self) -> bool {
        matches!(
            self,
            Self::AgentCreated
                | Self::AgentUpdated
                | Self::AgentArchived
                | Self::AgentCloned
                | Self::ConversationCreated
                | Self::ConversationUpdated
                | Self::ConversationArchived
                | Self::ParticipantJoined
                | Self::ParticipantLeft
                | Self::MessagePosted
                | Self::TurnQueued
                | Self::TurnStarted
                | Self::TurnEnded
                | Self::SessionOpened
                | Self::SessionReopened
                | Self::SessionLost
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Acp,
    Hutch,
    Client,
    Provider,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::Hutch => "hutch",
            Self::Client => "client",
            Self::Provider => "provider",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub kind: SourceKind,
    pub reference: String,
    pub seq: Option<u64>,
    pub direction: Option<Direction>,
}

impl Source {
    pub fn hutch(reference: impl Into<String>) -> Self {
        Self {
            kind: SourceKind::Hutch,
            reference: reference.into(),
            seq: None,
            direction: None,
        }
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("kind", Json::string(self.kind.as_str())),
            ("ref", Json::string(&self.reference)),
            ("seq", Json::from(self.seq)),
            (
                "direction",
                match self.direction {
                    Some(Direction::In) => Json::string("in"),
                    Some(Direction::Out) => Json::string("out"),
                    None => Json::Null,
                },
            ),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct RecordDraft {
    pub event_type: EventType,
    pub run_id: Option<String>,
    pub run_seq: Option<u32>,
    pub session_id: Option<String>,
    pub occurred_at: String,
    pub source: Source,
    pub payload: Json,
}

impl RecordDraft {
    pub fn new(
        event_type: EventType,
        run_id: impl Into<String>,
        occurred_at: impl Into<String>,
        source: Source,
        payload: Json,
    ) -> Self {
        Self {
            event_type,
            run_id: Some(run_id.into()),
            run_seq: None,
            session_id: None,
            occurred_at: occurred_at.into(),
            source,
            payload,
        }
    }

    pub fn store_scoped(
        event_type: EventType,
        occurred_at: impl Into<String>,
        source: Source,
        payload: Json,
    ) -> Self {
        Self {
            event_type,
            run_id: None,
            run_seq: None,
            session_id: None,
            occurred_at: occurred_at.into(),
            source,
            payload,
        }
    }

    pub fn with_session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn with_run_seq(mut self, run_seq: u32) -> Self {
        self.run_seq = Some(run_seq);
        self
    }

    pub fn to_json(
        &self,
        store_seq: u64,
        run_seq: Option<u32>,
        event_id: &str,
        recorded_at: &str,
    ) -> Json {
        let mut entries = vec![
            ("event_id", Json::string(event_id)),
            ("schema_version", Json::string(SCHEMA_VERSION)),
            ("store_seq", Json::from(store_seq)),
        ];
        if let Some(run_id) = &self.run_id {
            entries.push(("run_id", Json::string(run_id)));
            if let Some(run_seq) = run_seq {
                entries.push(("run_seq", Json::from(run_seq)));
            }
            entries.push(("session_id", Json::from(self.session_id.clone())));
        } else if let Some(session_id) = &self.session_id {
            entries.push(("session_id", Json::string(session_id)));
        }
        entries.extend([
            ("type", Json::string(self.event_type.as_str())),
            ("occurred_at", Json::string(&self.occurred_at)),
            ("recorded_at", Json::string(recorded_at)),
            ("source", self.source.to_json()),
            ("payload", self.payload.clone()),
        ]);
        Json::object(entries)
    }
}
