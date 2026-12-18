use std::sync::Arc;

use crate::json::Json;
use crate::policy::{Approval, ApprovalState, GateError, RuleError, RulePatch, RuleSpec, RuleView};
use crate::proposals::ProposalError;

use super::{Supervisor, SupervisorError};

impl Supervisor {
    pub fn decide_approval(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
    ) -> Result<Approval, SupervisorError> {
        self.shared
            .policy
            .decide(approval_id, decision, decided_by)
            .map_err(SupervisorError::Policy)
    }

    pub fn decide_approval_with_rule(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
        rule: Option<RuleSpec>,
    ) -> Result<Approval, GateError> {
        self.shared
            .policy
            .decide_with_rule(approval_id, decision, decided_by, rule)
    }

    pub fn park_proof_approval(&self, summary: &str) -> Result<Approval, String> {
        self.shared.policy.park_proof_approval(summary)
    }

    pub fn submit_proposal(&self, body: &Json) -> Result<Json, ProposalError> {
        self.shared.policy.submit_proposal(body)
    }

    pub fn approvals(
        &self,
        state: Option<ApprovalState>,
    ) -> Result<Vec<Approval>, SupervisorError> {
        self.shared
            .policy
            .approvals(state)
            .map_err(SupervisorError::Policy)
    }

    pub fn approval(&self, approval_id: &str) -> Result<Option<Approval>, SupervisorError> {
        self.shared
            .policy
            .approval(approval_id)
            .map_err(SupervisorError::Policy)
    }

    pub(crate) fn policy(&self) -> Arc<crate::policy::PolicyGate> {
        Arc::clone(&self.shared.policy)
    }

    pub fn create_rule(&self, spec: &RuleSpec, created_by: &str) -> Result<RuleView, RuleError> {
        self.shared.policy.create_rule(spec, created_by)
    }

    pub fn edit_rule(
        &self,
        rule_id: &str,
        patch: &RulePatch,
        edited_by: &str,
    ) -> Result<RuleView, RuleError> {
        self.shared.policy.edit_rule(rule_id, patch, edited_by)
    }

    pub fn revoke_rule(&self, rule_id: &str, revoked_by: &str) -> Result<RuleView, RuleError> {
        self.shared.policy.revoke_rule(rule_id, revoked_by)
    }

    pub fn rules(&self) -> Vec<RuleView> {
        self.shared.policy.list_rules()
    }
}
