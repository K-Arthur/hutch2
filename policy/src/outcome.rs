use crate::model::{Decision, MatchedRule, ReasonCode};

#[derive(Clone, Debug)]
pub(crate) struct Outcome {
    pub decision: Decision,
    pub reason: ReasonCode,
    pub matched: MatchedRule,
    pub explanation: String,
}

pub(crate) fn allow(
    reason: ReasonCode,
    matched: MatchedRule,
    explanation: impl Into<String>,
) -> Outcome {
    Outcome {
        decision: Decision::Allow,
        reason,
        matched,
        explanation: explanation.into(),
    }
}

pub(crate) fn park(
    reason: ReasonCode,
    matched: MatchedRule,
    explanation: impl Into<String>,
) -> Outcome {
    Outcome {
        decision: Decision::Park,
        reason,
        matched,
        explanation: explanation.into(),
    }
}

pub(crate) fn deny(
    reason: ReasonCode,
    matched: MatchedRule,
    explanation: impl Into<String>,
) -> Outcome {
    Outcome {
        decision: Decision::Deny,
        reason,
        matched,
        explanation: explanation.into(),
    }
}
