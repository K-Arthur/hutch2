use hutch_policy::{
    Action, ApprovalOption, ApprovalRequirement, Decision, MatchedRule, MatchedRuleKind,
    PolicyDecision, PolicyRequest, ReasonCode, Receipt,
};

use crate::json::Json;
use crate::proposals::draft::{BuildInput, Prepared};
use crate::proposals::records;
use crate::proposals::request;
use crate::proposals::{ProposalError, run_type};
use crate::time::{add_seconds, now_rfc3339};

use super::evaluate::{ProposalMeta, RunContext};
use super::{Approval, GateOutcome, PolicyGate, intent};

impl PolicyGate {
    pub fn submit_proposal(&self, body: &Json) -> Result<Json, ProposalError> {
        let run_id = request::run_id_only(body)?;
        if self.private.is_private(&run_id) || crate::policy::carve_out::is_private_run_id(&run_id)
        {
            return Err(private_refusal());
        }
        let parsed = request::parse(body)?;
        let detail = self
            .store
            .run(&parsed.run_id)
            .map_err(|error| store_error(error.to_string()))?
            .ok_or_else(|| {
                ProposalError::new("run_not_found", format!("unknown run {}", parsed.run_id))
            })?;
        if detail.run.state != "completed" {
            return Err(ProposalError::new(
                "run_not_completed",
                "a proposal can only come from a completed run",
            ));
        }
        self.ensure_policy_available()?;
        let store_records = self
            .store
            .records()
            .map_err(|error| store_error(error.to_string()))?;
        let proposal_id = records::new_proposal_id();
        let now = now_rfc3339();
        let prepared = crate::proposals::draft::build(BuildInput {
            proposal_id: &proposal_id,
            request: &parsed,
            bot_id: &detail.run.bot_id,
            app_data: &self.app_data,
            run_type: run_type::classify(&store_records, &parsed.run_id),
            now: &now,
        })?;
        records::append_proposed(&self.store, &parsed.run_id, prepared.record_json(&now))
            .map_err(store_error)?;
        self.park_prepared(&prepared, &now)
    }

    fn park_prepared(&self, prepared: &Prepared, now: &str) -> Result<Json, ProposalError> {
        let meta = ProposalMeta {
            summary: prepared.summary.clone(),
            summary_truncated: false,
            source_approval_id: prepared.proposal_id.clone(),
            correlated_tool_call_id: None,
            command: Some(prepared.render.clone()),
            kind: None,
            computer: None,
        };
        let outcome = self
            .evaluate_proposal_action(&prepared.run_id, prepared.action(), meta, now)
            .map_err(|message| {
                self.dispose_unparked(prepared, &message);
                ProposalError::new("proposal_park_failed", message)
            })?;
        match outcome {
            GateOutcome::Parked { approval, .. } => Ok(proposal_view(prepared, &approval)),
            GateOutcome::Immediate(decision) => {
                let detail = format!("proposal did not park: {}", decision.reason_code.as_str());
                self.dispose_unparked(prepared, &detail);
                Err(ProposalError::new("proposal_not_parked", detail))
            }
        }
    }

    fn dispose_unparked(&self, prepared: &Prepared, detail: &str) {
        let proposed = match records::find_proposed(&self.store, &prepared.proposal_id) {
            Ok(Some(proposed)) => proposed,
            _ => return,
        };
        if let Err(error) =
            records::append_disposed(&self.store, &proposed, "unassigned", "failed", detail)
        {
            eprintln!("hutch proposals: cannot record failed disposition: {error}");
        }
    }

    fn ensure_policy_available(&self) -> Result<(), ProposalError> {
        let files = self.files();
        if files.config.available {
            Ok(())
        } else {
            Err(ProposalError::new(
                "policy_unavailable",
                files
                    .config
                    .unavailable_reason
                    .clone()
                    .unwrap_or_else(|| "the policy layer is unavailable".to_string()),
            ))
        }
    }

    fn evaluate_proposal_action(
        &self,
        run_id: &str,
        action: Action,
        meta: ProposalMeta,
        now: &str,
    ) -> Result<GateOutcome, String> {
        if self.private.is_private(run_id) || crate::policy::carve_out::is_private_run_id(run_id) {
            return Err("private run cannot propose".to_string());
        }
        let context = self.context(run_id, now, false)?;
        let request = self.policy_request(run_id, action, &context, now);
        let mut decision = park_decision(self, &request, &context, now)?;
        let content = request.action.content_summary.clone().unwrap_or_default();
        let outcome = intent::run_checker(self, run_id, &context, &request.action, &content);
        if outcome.kind == intent::IntentVoteKind::Flag {
            decision.reason_code = ReasonCode::ParkIntentMismatch;
            decision.explanation =
                format!("intent checker flagged this proposal: {}", outcome.reason);
        }
        self.record(run_id, &request, &meta, decision, now, Some(&outcome))
    }
}

fn park_decision(
    _gate: &PolicyGate,
    request: &PolicyRequest,
    context: &RunContext,
    now: &str,
) -> Result<PolicyDecision, String> {
    let ttl = context.files.config.park_ttl_seconds;
    let expires_at = add_seconds(now, u64::from(ttl))
        .ok_or_else(|| "the approval expiry could not be computed".to_string())?;
    let approval = ApprovalRequirement {
        required: true,
        options: vec![ApprovalOption::ApproveOnce, ApprovalOption::Deny],
        expires_at,
        park_ttl_seconds: ttl,
    };
    Ok(PolicyDecision {
        decision_id: context.decision_id.clone(),
        request_id: request.request_id.clone(),
        decision: Decision::Park,
        reason_code: ReasonCode::ParkNewConsequentialAction,
        explanation: "skill and memory proposals always park for the user's decision; nothing is written before approval".to_string(),
        decided_at: now.to_string(),
        policy_version: context.files.config.version.clone(),
        matched_rule: MatchedRule::new(MatchedRuleKind::FailClosed),
        approval: Some(approval),
        effective_profile: None,
        receipt: Receipt::pending(),
    })
}

fn proposal_view(prepared: &Prepared, approval: &Approval) -> Json {
    Json::object(vec![
        ("proposal_id", Json::string(&prepared.proposal_id)),
        ("run_id", Json::string(&prepared.run_id)),
        ("run_type", Json::string(prepared.run_type.as_str())),
        ("origin", Json::string(prepared.origin.as_str())),
        ("kind", Json::string(prepared.kind.as_str())),
        ("target", Json::string(&prepared.target)),
        ("summary", Json::string(&prepared.summary)),
        ("state", Json::string(approval.state.as_str())),
        ("approval_id", Json::string(&approval.id)),
        ("approval", approval.to_json()),
        ("diff", prepared.diff.clone()),
    ])
}

fn private_refusal() -> ProposalError {
    ProposalError::new(
        "private_proposal_refused",
        "a private run cannot propose skills or memory edits; nothing was saved",
    )
}

fn store_error(message: String) -> ProposalError {
    ProposalError::new("store_error", message)
}
