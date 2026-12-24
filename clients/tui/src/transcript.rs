use serde_json::Value;

use crate::model::ToolCallJoin;
use crate::work::question::{AnsweredQuestion, QuestionCard};

mod build;
mod cost;

pub(crate) use build::Builder as TimelineBuilder;
pub(crate) use cost::CostSummary;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolState {
    Proposed,
    Running,
    Parked,
    Done,
    Failed,
    Denied,
}

impl ToolState {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Running => "running",
            Self::Parked => "parked",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Denied => "denied",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolView {
    pub id: String,
    pub name: String,
    pub command: String,
    pub output: String,
    pub status: ToolState,
    pub approval: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemKind {
    TurnCancelled,
    ContentMismatch,
}

impl SystemKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::TurnCancelled => "turn-cancelled",
            Self::ContentMismatch => "content-mismatch",
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::TurnCancelled => "Turn cancelled. The engine stopped this turn at your request.",
            Self::ContentMismatch => {
                "The streamed text and the final transcript disagree. The transcript content is authoritative."
            }
        }
    }
}

/// Where a message of yours is on its way to the channel, before a run exists
/// for it. Once a run does, the transcript is the record and this is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendState {
    /// Waiting for the run in progress to end.
    Queued,
    /// The channel refused it, for this reason.
    Failed(String),
}

/// A message of yours that is not in a run yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    pub text: String,
    pub state: SendState,
}

#[derive(Clone, Debug)]
pub enum ItemKind {
    User(String),
    /// Your message, queued or refused: shown at the end of the stream.
    Outgoing(Outgoing),
    Assistant(String),
    Tool(ToolView),
    System(SystemKind),
    Approval(String),
    Batch(Vec<String>),
    Question(QuestionCard),
    QuestionAnswered(AnsweredQuestion),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: ItemKind,
    pub time: Option<String>,
}

pub fn is_terminal_state(state: &str) -> bool {
    matches!(state, "completed" | "failed" | "cancelled" | "interrupted")
}

pub fn build_timeline(
    prompt: &str,
    records: &[Value],
    tool_calls: &[ToolCallJoin],
    run_state: &str,
    pending_approval: Option<&str>,
    created_at: &str,
) -> Vec<Item> {
    build::build_timeline(
        prompt,
        records,
        tool_calls,
        run_state,
        pending_approval,
        created_at,
    )
}

#[cfg(test)]
mod tests;
