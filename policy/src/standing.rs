use crate::model::{ActionClass, Scope, Thread};
use crate::time::is_expired;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleState {
    Active,
    Revoked,
    Expired,
    Exhausted,
}

impl RuleState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
            Self::Exhausted => "exhausted",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendException {
    pub thread_id: String,
    pub user_participated: bool,
    pub same_recipients: bool,
    pub attachment_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingRule {
    pub id: String,
    pub action_class: ActionClass,
    pub scope: Scope,
    pub expires_at: String,
    pub max_uses: u32,
    pub uses_used: u32,
    pub state: RuleState,
    pub send_exception: Option<SendException>,
}

impl StandingRule {
    pub fn effective_state(&self, now: &str) -> RuleState {
        if self.state != RuleState::Active {
            return self.state;
        }
        if self.uses_used >= self.max_uses {
            return RuleState::Exhausted;
        }
        if is_expired(&self.expires_at, now) {
            return RuleState::Expired;
        }
        RuleState::Active
    }

    pub fn send_exception_matches(&self, thread: &Thread) -> bool {
        let Some(exception) = &self.send_exception else {
            return false;
        };
        exception.thread_id == thread.id
            && exception.user_participated
            && exception.same_recipients
            && exception.attachment_count == 0
            && thread.user_participated
            && thread.same_recipients
            && thread.attachment_count == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleLookup {
    NotRequested,
    Missing,
    Found(Box<StandingRule>),
}

impl RuleLookup {
    pub fn not_requested() -> Self {
        Self::NotRequested
    }

    pub fn missing() -> Self {
        Self::Missing
    }

    pub fn found(rule: StandingRule) -> Self {
        Self::Found(Box::new(rule))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> StandingRule {
        StandingRule {
            id: "rule-1".to_string(),
            action_class: ActionClass::Write,
            scope: Scope {
                kind: crate::model::ScopeKind::Path,
                value: "/workspace".to_string(),
            },
            expires_at: "2026-12-12T01:00:00Z".to_string(),
            max_uses: 3,
            uses_used: 1,
            state: RuleState::Active,
            send_exception: None,
        }
    }

    #[test]
    fn expiry_wins_over_the_stored_state() {
        let rule = rule();
        assert_eq!(
            rule.effective_state("2026-12-12T00:30:00Z"),
            RuleState::Active
        );
        assert_eq!(
            rule.effective_state("2026-12-12T01:00:01Z"),
            RuleState::Expired
        );
    }

    #[test]
    fn the_use_counter_exhausts_a_rule() {
        let mut rule = rule();
        rule.uses_used = 3;
        assert_eq!(
            rule.effective_state("2026-12-12T00:30:00Z"),
            RuleState::Exhausted
        );
    }

    #[test]
    fn a_revoked_rule_never_reactivates() {
        let mut rule = rule();
        rule.state = RuleState::Revoked;
        assert_eq!(
            rule.effective_state("2026-12-12T00:30:00Z"),
            RuleState::Revoked
        );
    }
}
