use std::path::Path;

use hutch_policy::{
    CheckInput, Decision, IntentCheck, PolicyDecision, ProfileLookup, ReasonCode, RuleLookup,
    SpendSnapshot, check,
};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, payload};

use super::{GateOutcome, PolicyGate, bridge, queue, spend};

struct Prepared {
    request: hutch_policy::PolicyRequest,
    snapshot: SpendSnapshot,
    profile: ProfileLookup,
    decision_id: String,
    allowed_tools: Option<Vec<String>>,
}

impl PolicyGate {
    pub fn evaluate(
        &self,
        permission: &bridge::AcpPermission,
        run_id: &str,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let prepared = self.prepare(permission, run_id, now)?;
        let standing_rule = match self.rules.matching_rule(&prepared.request, now) {
            Some(rule) => RuleLookup::found(rule),
            None => RuleLookup::NotRequested,
        };
        let decision = check(CheckInput {
            request: &prepared.request,
            config: &self.files.config,
            profile: prepared.profile,
            standing_rule,
            spend: &prepared.snapshot,
            now,
            decision_id: &prepared.decision_id,
            intent_check: IntentCheck::NotRun,
            allowed_tools: prepared.allowed_tools.as_deref(),
        });
        let outcome = self.record(run_id, &prepared.request, permission, decision, now)?;
        self.count_use(run_id, &outcome)?;
        Ok(outcome)
    }

    fn prepare(
        &self,
        permission: &bridge::AcpPermission,
        run_id: &str,
        now: &str,
    ) -> Result<Prepared, String> {
        let detail = self
            .store
            .run(run_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
        let run = detail.run;
        let records = self.store.records().map_err(|error| error.to_string())?;
        let day = now.get(0..10).unwrap_or(now);
        let spend = spend::SpendBook::build(&records, run_id, day);
        let profile = self.files.profile_for_bot(&run.bot_id);
        let profile_id = match &profile {
            ProfileLookup::Present(profile) => Some(profile.id.clone()),
            _ => None,
        };
        let request_id = self.next_id("policy-request");
        let decision_id = self.next_id("policy-decision");
        let (workspace, allowed_tools) = self.bot_scope(&run.bot_id)?;
        let request = bridge::build_request(
            permission,
            &bridge::RequestFacts {
                run_id,
                session_id: run.session_id.as_deref(),
                bot_id: &run.bot_id,
                profile_id,
                prompt: &run.prompt,
                provider: run.provider.as_deref(),
                model: run.model.as_deref(),
                workspace: &workspace,
                cost_so_far: spend.run,
                policy_version: &self.files.config.version,
                now,
                request_id: &request_id,
                thread: None,
            },
        );
        Ok(Prepared {
            request,
            snapshot: SpendSnapshot {
                run: spend.run,
                day: spend.day,
                by_class: spend.by_class,
            },
            profile,
            decision_id,
            allowed_tools,
        })
    }

    fn bot_scope(&self, bot_id: &str) -> Result<(String, Option<Vec<String>>), String> {
        let bot = crate::bots::config::load_optional(&self.app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?;
        Ok(match bot {
            Some(bot) => (
                resolve_workspace(&self.app_data, &bot.workspace),
                Some(bot.tools),
            ),
            None => (self.files.workspace.to_string_lossy().to_string(), None),
        })
    }

    fn count_use(&self, run_id: &str, outcome: &GateOutcome) -> Result<(), String> {
        let GateOutcome::Immediate(decision) = outcome else {
            return Ok(());
        };
        if decision.decision != Decision::Allow
            || decision.reason_code != ReasonCode::AllowedByStandingRule
        {
            return Ok(());
        }
        let Some(rule_id) = &decision.matched_rule.id else {
            return Ok(());
        };
        self.rules
            .record_use(rule_id, run_id, &decision.decision_id)
    }

    fn record(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        permission: &bridge::AcpPermission,
        mut decision: PolicyDecision,
        now: &str,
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
        match approval_id {
            None => Ok(GateOutcome::Immediate(decision)),
            Some(approval_id) => {
                let approval =
                    self.enqueue(run_id, request, permission, &decision, approval_id, now)?;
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
        let payload = payload::policy_decision(bridge::decision_json(decision), approval_id);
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
        permission: &bridge::AcpPermission,
        decision: &PolicyDecision,
        approval_id: String,
        now: &str,
    ) -> Result<super::Approval, String> {
        let requirement = decision
            .approval
            .as_ref()
            .ok_or_else(|| "a park decision has no approval requirement".to_string())?;
        let options = requirement
            .options
            .iter()
            .map(|option| option.as_str().to_string())
            .collect();
        let command = if permission.summary_truncated {
            None
        } else if matches!(
            request.action.target.kind,
            hutch_policy::TargetKind::Command | hutch_policy::TargetKind::Url
        ) {
            Some(request.action.target.value.clone())
        } else {
            None
        };
        let park = queue::ParkRequest {
            approval_id: approval_id.clone(),
            run_id: run_id.to_string(),
            session_id: request.context.session_id.clone(),
            action_class: request.action.class.as_str().to_string(),
            action_tool: request.action.tool.clone(),
            target_kind: request.action.target.kind.as_str().to_string(),
            target_value: request.action.target.value.clone(),
            command,
            summary: permission.summary.clone(),
            summary_truncated: permission.summary_truncated,
            cost_so_far: request.context.cost_so_far,
            source_approval_id: permission.source_approval_id.clone(),
            correlated_tool_call_id: None,
            options,
            requested_at: now.to_string(),
            expires_at: requirement.expires_at.clone(),
            decision_id: decision.decision_id.clone(),
            policy_reason: decision.reason_code.as_str().to_string(),
        };
        self.queue.enqueue(park)
    }
}

fn resolve_workspace(app_data: &Path, workspace: &str) -> String {
    let path = Path::new(workspace);
    if path.is_absolute() {
        workspace.to_string()
    } else {
        app_data.join(path).to_string_lossy().to_string()
    }
}
