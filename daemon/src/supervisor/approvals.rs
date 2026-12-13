use crate::policy::{Approval, ApprovalState};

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

    pub fn approvals(
        &self,
        state: Option<ApprovalState>,
    ) -> Result<Vec<Approval>, SupervisorError> {
        self.shared
            .policy
            .approvals(state)
            .map_err(SupervisorError::Policy)
    }
}
