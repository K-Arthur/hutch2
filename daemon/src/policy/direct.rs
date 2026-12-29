//! Direct (non-agent) actions that still go through the policy gate, such as
//! a user-approved email send built from a daemon draft.

use hutch_policy::Action;

use crate::time::now_rfc3339;

use super::evaluate::ProposalMeta;
use super::{GateOutcome, PolicyGate};

/// The human-readable facts an approval card shows for a direct action.
pub struct DirectProposal {
    pub summary: String,
    pub summary_truncated: bool,
    pub source_approval_id: String,
    pub correlated_tool_call_id: Option<String>,
    pub command: Option<String>,
}

impl PolicyGate {
    /// Evaluate a daemon action that did not come from an agent tool call.
    /// The policy engine still decides allow/park/deny with the full context,
    /// but the bot tool allowlist does not apply and mail sends never inherit
    /// thread standing-rule exceptions.
    pub fn evaluate_direct_action(
        &self,
        run_id: &str,
        action: Action,
        proposal: &DirectProposal,
    ) -> Result<GateOutcome, String> {
        let now = now_rfc3339();
        let mut context = self.context(run_id, &now, false)?;
        context.allowed_tools = None;
        let meta = ProposalMeta {
            summary: proposal.summary.clone(),
            summary_truncated: proposal.summary_truncated,
            source_approval_id: proposal.source_approval_id.clone(),
            correlated_tool_call_id: proposal.correlated_tool_call_id.clone(),
            command: proposal.command.clone(),
            kind: None,
            computer: None,
        };
        self.evaluate_action_with(run_id, action, meta, context, &now, || None)
    }
}
