use crate::json::Json;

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
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Acp,
    ZeroclawLedger,
    Hutch,
    Client,
    Provider,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::ZeroclawLedger => "zeroclaw_ledger",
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
    pub run_id: String,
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
            run_id: run_id.into(),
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

    pub fn to_json(&self, store_seq: u64, run_seq: u32, event_id: &str, recorded_at: &str) -> Json {
        Json::object(vec![
            ("event_id", Json::string(event_id)),
            ("schema_version", Json::string("1.1.0")),
            ("store_seq", Json::from(store_seq)),
            ("run_id", Json::string(&self.run_id)),
            ("run_seq", Json::from(run_seq)),
            ("session_id", Json::from(self.session_id.clone())),
            ("type", Json::string(self.event_type.as_str())),
            ("occurred_at", Json::string(&self.occurred_at)),
            ("recorded_at", Json::string(recorded_at)),
            ("source", self.source.to_json()),
            ("payload", self.payload.clone()),
        ])
    }
}
