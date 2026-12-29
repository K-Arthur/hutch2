//! Bridge action evaluation: the gate check plus the optional computer
//! approval preparation, called once when an action parks.

use crate::json::Json;

use super::evaluate::ProposalMeta;
use super::{ActionProposal, GateOutcome, PolicyGate};

impl PolicyGate {
    pub fn evaluate_action(
        &self,
        run_id: &str,
        proposal: &ActionProposal,
        now: &str,
    ) -> Result<GateOutcome, String> {
        self.evaluate_action_previewed(run_id, proposal, now, || None)
    }

    /// As `evaluate_action`, but when the action parks, `prepare` runs once
    /// before the approval record is written (and never in a private run), so
    /// the record can carry the computer approval payload and picture id.
    pub fn evaluate_action_previewed<F>(
        &self,
        run_id: &str,
        proposal: &ActionProposal,
        now: &str,
        prepare: F,
    ) -> Result<GateOutcome, String>
    where
        F: FnOnce() -> Option<Json>,
    {
        let context = if self.private.is_private(run_id) {
            self.private_context(run_id, now, true)?
        } else {
            self.context(run_id, now, true)?
        };
        let kind = proposal
            .action
            .tool
            .starts_with("hutch.computer_")
            .then(|| "computer".to_string());
        let meta = ProposalMeta {
            summary: proposal.summary.clone(),
            summary_truncated: proposal.summary_truncated,
            source_approval_id: proposal.source_approval_id.clone(),
            correlated_tool_call_id: proposal.correlated_tool_call_id.clone(),
            command: None,
            kind,
            computer: None,
        };
        self.evaluate_action_with(run_id, proposal.action.clone(), meta, context, now, prepare)
    }
}
