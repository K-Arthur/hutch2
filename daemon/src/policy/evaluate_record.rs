use hutch_policy::{Decision, PolicyDecision};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, payload};

use super::evaluate::{ProposalMeta, command_for};
use super::{Approval, GateOutcome, PolicyGate, intent, queue};

impl PolicyGate {
    pub(super) fn record(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        meta: &ProposalMeta,
        mut decision: PolicyDecision,
        now: &str,
        intent_outcome: Option<&intent::IntentOutcome>,
    ) -> Result<GateOutcome, String> {
        let approval_id =
            (decision.decision == Decision::Park).then(|| self.next_id("hutch-approval"));
        decision.receipt.recorded = true;
        let sequence = self.persist_decision(
            run_id,
            request.context.session_id.as_deref(),
            &decision,
            approval_id.as_deref(),
        )?;
        decision.receipt.event_id = Some(format!("store-{sequence}"));
        if let Some(outcome) = intent_outcome {
            intent::record_check(
                &self.store,
                run_id,
                outcome,
                &decision,
                approval_id.as_deref(),
            )?;
        }
        match approval_id {
            None => Ok(GateOutcome::Immediate(decision)),
            Some(approval_id) => {
                let approval = self.enqueue(run_id, request, meta, &decision, approval_id, now)?;
                Ok(GateOutcome::Parked {
                    decision,
                    approval: Box::new(approval),
                })
            }
        }
    }

    fn persist_decision(
        &self,
        run_id: &str,
        session_id: Option<&str>,
        decision: &PolicyDecision,
        approval_id: Option<&str>,
    ) -> Result<u64, String> {
        let payload = payload::policy_decision(super::bridge::decision_json(decision), approval_id);
        let mut draft = RecordDraft::new(
            EventType::PolicyDecision,
            run_id,
            decision.decided_at.clone(),
            Source::hutch("policy"),
            payload,
        );
        if let Some(session_id) = session_id {
            draft = draft.with_session(session_id);
        }
        let record = self
            .store
            .append(draft)
            .map_err(|error| error.to_string())?;
        Ok(record.get("store_seq").and_then(Json::as_u64).unwrap_or(0))
    }

    fn enqueue(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        meta: &ProposalMeta,
        decision: &PolicyDecision,
        approval_id: String,
        now: &str,
    ) -> Result<Approval, String> {
        let requirement = decision
            .approval
            .as_ref()
            .ok_or_else(|| "a park decision has no approval requirement".to_string())?;
        let is_computer =
            meta.kind.as_deref() == Some("computer") && request.action.class.as_str() == "network";
        let options = requirement
            .options
            .iter()
            .map(|option| option.as_str().to_string())
            .map(|option| {
                if is_computer && option == "approve_class" {
                    "allow_run".to_string()
                } else {
                    option
                }
            })
            .collect();
        let command = meta
            .command
            .clone()
            .or_else(|| command_for(request, meta.summary_truncated));
        let park = queue::ParkRequest {
            approval_id: approval_id.clone(),
            run_id: run_id.to_string(),
            session_id: request.context.session_id.clone(),
            action_class: request.action.class.as_str().to_string(),
            action_tool: request.action.tool.clone(),
            target_kind: request.action.target.kind.as_str().to_string(),
            target_value: request.action.target.value.clone(),
            kind: meta.kind.clone(),
            computer: meta.computer.clone(),
            command,
            summary: meta.summary.clone(),
            summary_truncated: meta.summary_truncated,
            cost_so_far: request.context.cost_so_far,
            source_approval_id: meta.source_approval_id.clone(),
            correlated_tool_call_id: meta.correlated_tool_call_id.clone(),
            options,
            requested_at: now.to_string(),
            expires_at: requirement.expires_at.clone(),
            decision_id: decision.decision_id.clone(),
            policy_reason: decision.reason_code.as_str().to_string(),
        };
        self.enqueue_and_notify(park)
    }
}
