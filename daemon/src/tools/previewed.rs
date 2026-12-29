//! Computer-approval preparation on the tool host.

use hutch_policy::{Decision, ReasonCode};

use crate::json::Json;
use crate::time::now_rfc3339;

use super::{CallResult, GateOutcome, ProposedCall, ToolExecution, ToolHost, proposal_for};

impl ToolHost {
    /// As `run_guarded`, with `prepare` called once when the gate parks the
    /// action (never in a private run), so the approval record can carry a
    /// computer payload and picture id.
    pub fn run_guarded_previewed<G, F, P>(
        &self,
        call: &ProposedCall,
        revalidate: G,
        executor: F,
        prepare: P,
    ) -> Result<CallResult, String>
    where
        G: FnOnce() -> Result<(), String>,
        F: FnOnce() -> Result<ToolExecution, String>,
        P: FnOnce() -> Option<Json>,
    {
        let now = now_rfc3339();
        self.record_proposal(call, &now)?;
        if let Some(reason) = crate::policy::carve_out::sensitive_class_refusal(call.action.class) {
            return self.deny_with(
                call,
                Decision::Deny,
                ReasonCode::DeniedBarredClass,
                None,
                &now,
                reason.to_string(),
            );
        }
        let proposal = proposal_for(call);
        let outcome =
            self.gate
                .evaluate_action_previewed(&call.run_id, &proposal, &now, prepare)?;
        let mut executor = Some(executor);
        match outcome {
            GateOutcome::Immediate(decision) if decision.decision == Decision::Allow => {
                let executor = executor.take().ok_or("executor missing")?;
                self.execute(call, &decision, None, &now, executor)
            }
            GateOutcome::Immediate(decision) => {
                self.deny(call, &decision, None, &now, decision.explanation.clone())
            }
            GateOutcome::Parked { decision, approval } => {
                self.complete_parked(call, &decision, &approval, revalidate, executor, &now)
            }
        }
    }
}
