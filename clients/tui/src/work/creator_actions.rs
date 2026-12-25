//! Pure planning for Creator Studio queue actions. The steps mirror the
//! desktop Post Inspector so both clients walk a post through the same daemon
//! state machine: idea -> draft -> review -> scheduled -> approved.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApproveStep {
    Draft,
    Submit,
    Schedule,
    Reschedule,
    Approve,
}

impl ApproveStep {
    pub fn action(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Submit => "submit",
            Self::Schedule => "schedule",
            Self::Reschedule => "reschedule",
            Self::Approve => "approve",
        }
    }

    pub fn needs_slot(self) -> bool {
        matches!(self, Self::Schedule | Self::Reschedule)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelAction {
    ReleaseSlot,
    DeleteDraft,
}

fn already_out(state: &str) -> bool {
    matches!(state, "publishing" | "published" | "drafted_in_app")
}

/// Steps that take a post in `state` to scheduled and approved.
pub fn approve_steps(state: &str) -> Result<Vec<ApproveStep>, String> {
    use ApproveStep::{Approve, Draft, Reschedule, Schedule, Submit};
    match state {
        "idea" => Ok(vec![Draft, Submit, Schedule, Approve]),
        "draft" => Ok(vec![Submit, Schedule, Approve]),
        "review" => Ok(vec![Schedule, Approve]),
        "scheduled" => Ok(vec![Approve]),
        "missed" | "failed" => Ok(vec![Reschedule, Approve]),
        other if already_out(other) => Err(format!(
            "this post is already {}; nothing to approve",
            other.replace('_', " ")
        )),
        other => Err(format!("cannot approve a post in state {other}")),
    }
}

/// What cancelling means for a post in `state`: a scheduled post gives up its
/// slot, an earlier one is deleted, and a post that went out cannot be undone.
pub fn cancel_action(state: &str) -> Result<CancelAction, String> {
    match state {
        "scheduled" => Ok(CancelAction::ReleaseSlot),
        "idea" | "draft" | "review" | "failed" | "missed" => Ok(CancelAction::DeleteDraft),
        other if already_out(other) => Err(format!(
            "published posts cannot be cancelled here; this one is {}",
            other.replace('_', " ")
        )),
        other => Err(format!("cannot cancel a post in state {other}")),
    }
}

/// The daemon's pre-flight report for one post.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preflight {
    pub blocked: bool,
    pub pass: u64,
    pub warn: u64,
    pub fail: u64,
    failing: Vec<String>,
}

impl Preflight {
    pub fn from_json(report: &Value) -> Self {
        let summary = report.get("summary");
        let count = |key: &str| {
            summary
                .and_then(|s| s.get(key))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let failing = report
            .get("checks")
            .and_then(Value::as_array)
            .map(|checks| {
                checks
                    .iter()
                    .filter(|check| check.get("status").and_then(Value::as_str) == Some("fail"))
                    .map(describe_check)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            blocked: report
                .get("blocked")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            pass: count("pass"),
            warn: count("warn"),
            fail: count("fail"),
            failing,
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "{} pass · {} warn · {} fail",
            self.pass, self.warn, self.fail
        )
    }

    pub fn failing_text(&self) -> String {
        self.failing.join("; ")
    }
}

fn describe_check(check: &Value) -> String {
    let label = check
        .get("label")
        .or_else(|| check.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("check");
    match check.get("detail").and_then(Value::as_str) {
        Some(detail) if !detail.is_empty() => format!("{label}: {detail}"),
        _ => label.to_string(),
    }
}
