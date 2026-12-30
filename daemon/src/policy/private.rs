use hutch_policy::{Decision, PolicyDecision, ProfileLookup};

use super::evaluate::{ProposalMeta, RunContext, command_for};
use super::{Approval, ApprovalState, GateError, GateOutcome, PolicyGate, spend};
impl PolicyGate {
    pub(super) fn private_context(
        &self,
        run_id: &str,
        now: &str,
        strict_tools: bool,
    ) -> Result<RunContext, String> {
        let snapshot = self
            .private
            .snapshot(run_id)
            .ok_or_else(|| format!("private run {run_id} is not active"))?;
        let records = self.store.records().map_err(|error| error.to_string())?;
        let day = now.get(0..10).unwrap_or(now);
        let spend = spend::SpendBook::build(&records, run_id, day);
        let files = self.files();
        let profile = files.profile_for_bot(&snapshot.bot_id);
        let profile_id = match &profile {
            ProfileLookup::Present(profile) => Some(profile.id.clone()),
            _ => None,
        };
        let scope = if strict_tools {
            self.bot_scope_strict(&snapshot.bot_id, &files)?
        } else {
            self.bot_scope(&snapshot.bot_id, &files)?
        };
        let prompt = snapshot.prompt.unwrap_or_default();
        Ok(RunContext {
            session_id: snapshot.session_id,
            bot_id: snapshot.bot_id,
            profile_id,
            provider: Some(snapshot.provider_id),
            model: Some(snapshot.model),
            workspace: scope.workspace,
            spend,
            profile,
            allowed_tools: scope.tools,
            allowed_domains: scope.domains,
            request_id: self.next_id("policy-request"),
            decision_id: self.next_id("policy-decision"),
            private: true,
            stated_intent: prompt,
            channel: None,
            files,
        })
    }

    pub(super) fn record_private(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        meta: &ProposalMeta,
        mut decision: PolicyDecision,
        now: &str,
    ) -> Result<GateOutcome, String> {
        decision.receipt.recorded = false;
        decision.receipt.event_id = None;
        if decision.decision != Decision::Park {
            return Ok(GateOutcome::Immediate(decision));
        }
        let requirement = decision
            .approval
            .as_ref()
            .ok_or_else(|| "a park decision has no approval requirement".to_string())?;
        let approval = Approval {
            id: self.private.mint_approval_id(),
            run_id: run_id.to_string(),
            session_id: request.context.session_id.clone(),
            state: ApprovalState::Pending,
            action_class: request.action.class.as_str().to_string(),
            action_tool: request.action.tool.clone(),
            target_kind: request.action.target.kind.as_str().to_string(),
            target_value: request.action.target.value.clone(),
            command: command_for(request, meta.summary_truncated),
            summary: meta.summary.clone(),
            summary_truncated: meta.summary_truncated,
            cost_so_far: request.context.cost_so_far,
            backend: "zeroclaw".to_string(),
            source_approval_id: meta.source_approval_id.clone(),
            correlated_tool_call_id: meta.correlated_tool_call_id.clone(),
            options: requirement
                .options
                .iter()
                .map(|option| option.as_str().to_string())
                .collect(),
            requested_at: now.to_string(),
            expires_at: requirement.expires_at.clone(),
            decided_at: None,
            decided_by: None,
            decision: None,
            standing_rule_id: None,
            policy_reason: Some(decision.reason_code.as_str().to_string()),
            decision_id: Some(decision.decision_id.clone()),
            intent_flag: None,
            kind: None,
            computer: None,
            run_seq: 0,
            store_seq: 0,
        };
        self.private.enqueue_approval(approval.clone());
        Ok(GateOutcome::Parked {
            decision,
            approval: Box::new(approval),
        })
    }

    pub(super) fn decide_private(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
        rule_present: bool,
    ) -> Option<Result<Approval, GateError>> {
        if !self.private.has_approval(approval_id) {
            return None;
        }
        if decision == "approve_class" || rule_present {
            return Some(Err(GateError::new(
                "private_approval_class_not_supported",
                "a standing rule would outlive a private run; approve once or deny",
            )));
        }
        Some(
            self.private
                .decide(approval_id, decision, decided_by)
                .map_err(|message| GateError::new("approval_decision_failed", message)),
        )
    }
}
