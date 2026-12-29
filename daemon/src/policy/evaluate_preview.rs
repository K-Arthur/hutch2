//! Bridge action evaluation: the gate check plus the optional computer
//! approval preparation, called once when an action parks.

use crate::json::Json;

use super::evaluate::{ProposalMeta, proposal_meta};
use super::{ActionProposal, GateOutcome, PolicyGate, intent};

impl PolicyGate {
    /// Evaluates a coding engine action in an explicit workspace.
    pub fn evaluate_coding_action(
        &self,
        run_id: &str,
        workspace: &std::path::Path,
        proposal: &ActionProposal,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let mut context = self.context(run_id, now, true)?;
        context.workspace = workspace.to_string_lossy().to_string();
        context.allowed_tools = None;
        let meta = proposal_meta(proposal);
        self.evaluate_action_with(run_id, proposal.action.clone(), meta, context, now, || None)
    }

    pub fn evaluate_action(
        &self,
        run_id: &str,
        proposal: &ActionProposal,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let context = if self.private.is_private(run_id) {
            self.private_context(run_id, now, true)?
        } else {
            self.context(run_id, now, true)?
        };
        let meta = proposal_meta(proposal);
        self.evaluate_action_with(run_id, proposal.action.clone(), meta, context, now, || None)
    }

    /// When the action parks, `prepare` runs once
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

    /// A group turn's prompt holds other agents' words; its intent is the
    /// person's message that started the turn, and nothing an agent wrote.
    pub(super) fn run_intent(
        &self,
        bot_id: &str,
        prompt: &str,
        origin_ref: Option<&str>,
    ) -> String {
        match origin_ref.and_then(|origin| crate::conversations::stated_intent(&self.store, origin))
        {
            Some(intent) => intent,
            None => intent::stated_intent(&self.app_data, bot_id, prompt, origin_ref),
        }
    }
}
