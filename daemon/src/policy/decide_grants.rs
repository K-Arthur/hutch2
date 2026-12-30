//! `allow_run` decisions for computer approvals: a run-scoped site grant,
//! never a standing rule.

use super::{Approval, ApprovalState, GateError, PolicyGate};

impl PolicyGate {
    fn grant_target(&self, approval: &Approval) -> Result<(String, String), GateError> {
        let host = crate::computer::page::web_url(&approval.target_value)
            .map_err(|reason| {
                GateError::new(
                    "invalid_approval",
                    format!("this approval has no site address to grant: {reason}"),
                )
            })?
            .host;
        let bot_id = self
            .store
            .run(&approval.run_id)
            .map_err(|error| GateError::new("approval_decision_failed", error.to_string()))?
            .map(|detail| detail.run.bot_id)
            .ok_or_else(|| {
                GateError::new(
                    "approval_decision_failed",
                    "the run for this computer approval is missing",
                )
            })?;
        Ok((host, bot_id))
    }

    /// `allow_run` allows one computer site for the rest of one run. It is
    /// offered only on a computer approval and never creates a standing rule.
    pub(super) fn decide_allow_run(
        &self,
        approval_id: &str,
        decided_by: &str,
        rule_present: bool,
    ) -> Result<Approval, GateError> {
        if rule_present {
            return Err(GateError::new(
                "invalid_standing_rule",
                "allow_run is a run grant; it does not take a standing rule",
            ));
        }
        if decided_by == "phone" {
            return Err(GateError::new(
                "allow_run_computer_only",
                "Allow on this site for this run is on the computer only",
            ));
        }
        let approval = self.pending_approval(approval_id)?;
        if approval.kind.as_deref() != Some("computer")
            || approval.action_class != "network"
            || !approval.options.iter().any(|option| option == "allow_run")
        {
            return Err(GateError::new(
                "invalid_decision",
                "allow_run is not offered for this approval",
            ));
        }
        if approval.state != ApprovalState::Pending {
            return self
                .queue
                .decide_with_rule(&approval.id, "allow_run", decided_by, None)
                .map_err(|message| GateError::new("approval_decision_failed", message));
        }
        let (host, bot_id) = self.grant_target(&approval)?;
        let decided = self
            .queue
            .decide_with_rule(&approval.id, "allow_run", decided_by, None)
            .map_err(|message| GateError::new("approval_decision_failed", message))?;
        self.record_override(&decided, "allow_run", decided_by)?;
        let grant =
            super::grants::new_grant(&approval.run_id, &bot_id, &approval.action_class, &host);
        let mut grants = self
            .run_grants
            .lock()
            .map_err(|_| GateError::new("approval_decision_failed", "grant map unavailable"))?;
        grants.insert(approval.run_id.clone(), grant);
        Ok(decided)
    }
}
